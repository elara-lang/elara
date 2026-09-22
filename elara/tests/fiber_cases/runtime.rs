use core::mem::size_of;
use core::ptr::{NonNull, null_mut};
use std::cell::RefCell;
use std::rc::Rc;

use elara::compiler::{CompiledExprKind, compile_module};
use elara::gc::GcAllocator;
use elara::parser::parse_module;
use elara::status::ElaraStatus;
use elara::value::{GcHeader, InternPool, ObjString, ObjTuple, ObjType, Value};
use elara::vm::{CallFrame, FiberContext, FiberRuntime, FiberStep, ObjFiber};

fn function_value(header: &mut GcHeader) -> Value {
    Value::from_obj(
        NonNull::new(&raw mut *header).expect("non-null"),
        ObjType::Closure,
    )
}

fn string_bytes(value: Value) -> Vec<u8> {
    assert!(value.is_obj_type(ObjType::String), "expected string");
    // SAFETY: The value tag was verified as ObjType::String and points to a
    // live immutable ObjString.
    unsafe { (*value.as_obj().cast::<ObjString>()).as_bytes().to_vec() }
}

fn tuple_values(value: Value) -> Vec<Value> {
    assert!(value.is_obj_type(ObjType::Tuple), "expected tuple");
    // SAFETY: The value tag was verified as ObjType::Tuple and points to a
    // live immutable ObjTuple.
    unsafe { (*value.as_obj().cast::<ObjTuple>()).values().to_vec() }
}

fn cleanup_objects(alloc: &mut GcAllocator, all_objects: *mut GcHeader, pool: &mut InternPool) {
    // SAFETY: Every object on `all_objects` was allocated by the constructors
    // and interning pool above; buffers are freed before their headers.
    unsafe {
        let mut current = all_objects;
        while !current.is_null() {
            let next = (*current).next;
            match (*current).obj_type {
                ObjType::String => {
                    let string = current.cast::<ObjString>();
                    let bytes = ObjString::alloc_size((*string).byte_len as usize);
                    alloc.free_bytes(current.cast::<u8>(), bytes);
                }
                ObjType::Tuple => {
                    let tuple = current.cast::<ObjTuple>();
                    alloc.free_bytes(
                        current.cast::<u8>(),
                        ObjTuple::alloc_size((*tuple).len as usize),
                    );
                }
                ObjType::Fiber => {
                    let fiber = current.cast::<ObjFiber>();
                    if !(*fiber).stack.is_null() {
                        alloc.free_bytes(
                            (*fiber).stack.cast::<u8>(),
                            (*fiber).stack_capacity as usize * size_of::<Value>(),
                        );
                    }
                    if !(*fiber).frames.is_null() {
                        alloc.free_bytes(
                            (*fiber).frames.cast::<u8>(),
                            (*fiber).frame_capacity as usize * size_of::<CallFrame>(),
                        );
                    }
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjFiber>());
                }
                _ => {}
            }
            current = next;
        }
    }
    pool.clear_buckets(alloc);
    assert_eq!(alloc.bytes_allocated, 0);
}

pub fn fibers_pass_values_in_and_out_through_create_resume_and_yield() {
    let compiled = compile_module(
        &parse_module("fn produce(v: int) {\n    return yield v\n}\n")
            .expect("yield source parses"),
    )
    .expect("yield source compiles");
    let produce = compiled.function("produce").expect("produce function");
    assert_eq!(
        produce.returns[0].value.as_ref().expect("yield value").kind,
        CompiledExprKind::Yield
    );
    let error = compile_module(&parse_module("yield 1\n").expect("top-level yield parses"))
        .expect_err("top-level yield must fail");
    assert_eq!(error.status, ElaraStatus::ErrSyntax);
    assert_eq!(error.message, "yield outside function");

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let mut context = FiberContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let mut runtime = FiberRuntime::new(&mut context).expect("fiber runtime");
    let root = runtime.root_fiber();
    assert_eq!(
        string_bytes(runtime.status(root).expect("root status")),
        b"running"
    );

    let mut callable_header = GcHeader::new(ObjType::Closure, 0);
    let callable = function_value(&mut callable_header);
    let fiber = runtime
        .create(&mut context, callable, 1, false)
        .expect("create one-param fiber");
    assert_eq!(
        string_bytes(runtime.status(fiber).expect("status")),
        b"suspended"
    );

    let calls = Rc::new(RefCell::new(Vec::new()));
    let outcome = Rc::new(RefCell::new(Ok(Value::from_i48(43))));
    let mut invoke = {
        let calls = Rc::clone(&calls);
        let outcome = Rc::clone(&outcome);
        move |callee: Value, args: &[Value]| -> Result<Value, elara::vm::RaisedError> {
            calls.borrow_mut().push((callee, args.to_vec()));
            outcome.borrow().clone()
        }
    };
    let result = runtime
        .resume(&mut context, fiber, Value::from_i48(42), &mut invoke)
        .expect("resume fiber");
    assert_eq!(tuple_values(result), [Value::TRUE, Value::from_i48(43)]);
    assert_eq!(
        calls.borrow().as_slice(),
        [(callable, vec![Value::from_i48(42)])]
    );
    assert_eq!(
        string_bytes(runtime.status(fiber).expect("dead status")),
        b"dead"
    );
    assert_eq!(
        string_bytes(runtime.status(root).expect("root running")),
        b"running"
    );

    let error = runtime
        .resume(&mut context, fiber, Value::from_i48(1), &mut invoke)
        .expect_err("dead fiber cannot resume");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "Cannot resume non-suspended fiber");

    calls.borrow_mut().clear();
    let zero_fiber = runtime
        .create(&mut context, callable, 0, false)
        .expect("create zero-param fiber");
    *outcome.borrow_mut() = Ok(Value::NIL);
    let result = runtime
        .resume(&mut context, zero_fiber, Value::from_i48(99), &mut invoke)
        .expect("resume zero-param fiber");
    assert_eq!(tuple_values(result), [Value::TRUE, Value::NIL]);
    assert_eq!(calls.borrow().as_slice(), [(callable, Vec::new())]);

    calls.borrow_mut().clear();
    let mut yielding_header = GcHeader::new(ObjType::Closure, 0);
    let yielding_callable = function_value(&mut yielding_header);
    let yielding_fiber = runtime
        .create(&mut context, yielding_callable, 1, false)
        .expect("create yielding fiber");
    let steps = Rc::new(RefCell::new(vec![
        FiberStep::Yield(Value::from_i48(11)),
        FiberStep::Return(Value::from_i48(22)),
    ]));
    let mut step_invoke = {
        let calls = Rc::clone(&calls);
        let steps = Rc::clone(&steps);
        move |callee: Value, args: &[Value]| -> Result<FiberStep, elara::vm::RaisedError> {
            calls.borrow_mut().push((callee, args.to_vec()));
            Ok(steps.borrow_mut().remove(0))
        }
    };
    let result = runtime
        .resume_step(
            &mut context,
            yielding_fiber,
            Value::from_i48(10),
            &mut step_invoke,
        )
        .expect("fiber yields");
    assert_eq!(tuple_values(result), [Value::TRUE, Value::from_i48(11)]);
    assert_eq!(
        calls.borrow().as_slice(),
        [(yielding_callable, vec![Value::from_i48(10)])]
    );
    assert_eq!(
        string_bytes(runtime.status(yielding_fiber).expect("suspended yield")),
        b"suspended"
    );
    assert_eq!(
        string_bytes(runtime.status(root).expect("root running")),
        b"running"
    );
    let result = runtime
        .resume_step(
            &mut context,
            yielding_fiber,
            Value::from_i48(20),
            &mut step_invoke,
        )
        .expect("fiber resumes and returns");
    assert_eq!(tuple_values(result), [Value::TRUE, Value::from_i48(22)]);
    assert_eq!(
        calls.borrow().last().cloned(),
        Some((yielding_callable, vec![Value::from_i48(20)]))
    );
    assert_eq!(
        string_bytes(runtime.status(yielding_fiber).expect("dead after return")),
        b"dead"
    );

    let error = runtime
        .create(&mut context, Value::from_i48(1), 0, false)
        .expect_err("non-function create");
    assert_eq!(error.message, "fiber.create expects a function");
    for (fixed_params, variadic) in [(2, false), (1, true)] {
        let error = runtime
            .create(&mut context, callable, fixed_params, variadic)
            .expect_err("invalid fiber signature");
        assert_eq!(
            error.message,
            "fiber function must take zero or one parameter"
        );
    }
    let error = runtime
        .status(Value::from_i48(1))
        .expect_err("status non-fiber");
    assert_eq!(error.message, "fiber.status expects a fiber");
    let error = runtime
        .resume(&mut context, Value::from_i48(1), Value::NIL, &mut invoke)
        .expect_err("resume non-fiber");
    assert_eq!(error.message, "fiber.resume expects a fiber");

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}

pub fn nested_fiber_chains_switch_statuses_suspended_running_normal_dead() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let mut context = FiberContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let mut runtime = FiberRuntime::new(&mut context).expect("fiber runtime");
    let root = runtime.root_fiber();
    let mut child_header = GcHeader::new(ObjType::Closure, 0);
    let child_fn = function_value(&mut child_header);
    let mut grandchild_header = GcHeader::new(ObjType::Closure, 0);
    let grandchild_fn = function_value(&mut grandchild_header);
    let child = runtime
        .create(&mut context, child_fn, 0, false)
        .expect("child fiber");
    let grandchild = runtime
        .create(&mut context, grandchild_fn, 0, false)
        .expect("grandchild fiber");
    assert_eq!(
        string_bytes(runtime.status(root).expect("root")),
        b"running"
    );
    assert_eq!(
        string_bytes(runtime.status(child).expect("child")),
        b"suspended"
    );
    assert_eq!(
        string_bytes(runtime.status(grandchild).expect("grandchild")),
        b"suspended"
    );

    let child_resume = runtime
        .begin_resume(child, Value::from_i48(1))
        .expect("begin child resume");
    assert_eq!(string_bytes(runtime.status(root).expect("root")), b"normal");
    assert_eq!(
        string_bytes(runtime.status(child).expect("child")),
        b"running"
    );
    assert_eq!(
        string_bytes(runtime.status(grandchild).expect("grandchild")),
        b"suspended"
    );
    let grandchild_resume = runtime
        .begin_resume(grandchild, Value::from_i48(2))
        .expect("begin grandchild resume");
    assert_eq!(string_bytes(runtime.status(root).expect("root")), b"normal");
    assert_eq!(
        string_bytes(runtime.status(child).expect("child")),
        b"normal"
    );
    assert_eq!(
        string_bytes(runtime.status(grandchild).expect("grandchild")),
        b"running"
    );

    let grand_result = runtime
        .finish_resume(&mut context, grandchild_resume, Ok(Value::from_i48(22)))
        .expect("finish grandchild");
    assert_eq!(
        tuple_values(grand_result),
        [Value::TRUE, Value::from_i48(22)]
    );
    assert_eq!(
        string_bytes(runtime.status(grandchild).expect("grandchild")),
        b"dead"
    );
    assert_eq!(
        string_bytes(runtime.status(child).expect("child")),
        b"running"
    );
    assert_eq!(string_bytes(runtime.status(root).expect("root")), b"normal");

    let child_result = runtime
        .finish_resume(&mut context, child_resume, Ok(Value::from_i48(11)))
        .expect("finish child");
    assert_eq!(
        tuple_values(child_result),
        [Value::TRUE, Value::from_i48(11)]
    );
    assert_eq!(string_bytes(runtime.status(child).expect("child")), b"dead");
    assert_eq!(
        string_bytes(runtime.status(root).expect("root")),
        b"running"
    );

    let error = runtime
        .begin_resume(child, Value::NIL)
        .expect_err("dead child cannot resume");
    assert_eq!(error.message, "Cannot resume non-suspended fiber");
    let error = runtime
        .begin_resume(root, Value::NIL)
        .expect_err("running root cannot resume");
    assert_eq!(error.message, "Cannot resume non-suspended fiber");

    let yielding_child = runtime
        .create(&mut context, child_fn, 0, false)
        .expect("yielding child fiber");
    let token = runtime
        .begin_resume(yielding_child, Value::from_i48(3))
        .expect("begin yielding child");
    assert_eq!(string_bytes(runtime.status(root).expect("root")), b"normal");
    assert_eq!(
        string_bytes(runtime.status(yielding_child).expect("child")),
        b"running"
    );
    let result = runtime
        .finish_step(
            &mut context,
            token,
            Ok(FiberStep::Yield(Value::from_i48(5))),
        )
        .expect("child yields");
    assert_eq!(tuple_values(result), [Value::TRUE, Value::from_i48(5)]);
    assert_eq!(
        string_bytes(runtime.status(yielding_child).expect("child suspended")),
        b"suspended"
    );
    assert_eq!(
        string_bytes(runtime.status(root).expect("root")),
        b"running"
    );
    let token = runtime
        .begin_resume(yielding_child, Value::from_i48(4))
        .expect("resume yielding child");
    assert_eq!(
        string_bytes(runtime.status(yielding_child).expect("child running")),
        b"running"
    );
    assert_eq!(string_bytes(runtime.status(root).expect("root")), b"normal");
    let result = runtime
        .finish_step(
            &mut context,
            token,
            Ok(FiberStep::Return(Value::from_i48(6))),
        )
        .expect("child returns");
    assert_eq!(tuple_values(result), [Value::TRUE, Value::from_i48(6)]);
    assert_eq!(
        string_bytes(runtime.status(yielding_child).expect("child dead")),
        b"dead"
    );
    assert_eq!(
        string_bytes(runtime.status(root).expect("root")),
        b"running"
    );

    let yielded = runtime
        .yield_root(Value::from_i48(7))
        .expect("root host yield");
    assert_eq!(yielded, Value::from_i48(7));
    assert_eq!(
        string_bytes(runtime.status(root).expect("root suspended")),
        b"suspended"
    );
    let resumed = runtime
        .resume_root(Value::from_i48(8))
        .expect("root host resume");
    assert_eq!(resumed, Value::from_i48(8));
    assert_eq!(
        string_bytes(runtime.status(root).expect("root running")),
        b"running"
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
