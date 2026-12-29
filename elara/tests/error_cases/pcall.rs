use core::ptr::null_mut;
use std::cell::RefCell;
use std::rc::Rc;

use elara::compiler::{CallStep, PcallContext, PcallKind, compile_module, protected_call};
use elara::gc::GcAllocator;
use elara::parser::parse_module;
use elara::status::ElaraStatus;
use elara::value::{GcHeader, InternPool, ObjString, ObjTuple, ObjType, Value};
use elara::vm::RaisedError;

fn tuple_values(value: Value) -> Vec<Value> {
    assert!(value.is_obj_type(ObjType::Tuple), "expected tuple");
    // SAFETY: The value tag was verified as ObjType::Tuple and points to a
    // live immutable ObjTuple.
    unsafe { (*value.as_obj().cast::<ObjTuple>()).values().to_vec() }
}

fn string_bytes(value: Value) -> Vec<u8> {
    assert!(value.is_obj_type(ObjType::String), "expected string");
    // SAFETY: The value tag was verified as ObjType::String and points to a
    // live immutable ObjString.
    unsafe { (*value.as_obj().cast::<ObjString>()).as_bytes().to_vec() }
}

fn function_value(header: &mut GcHeader) -> Value {
    Value::from_obj(
        core::ptr::NonNull::new(&raw mut *header).expect("non-null"),
        ObjType::Closure,
    )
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
                _ => {}
            }
            current = next;
        }
    }
    pool.clear_buckets(alloc);
    assert_eq!(alloc.bytes_allocated, 0);
}

pub fn pcall_returns_true_result_and_false_error_tuples_without_c_stack_recursion() {
    let compiled = compile_module(
        &parse_module(
            "fn target(a: int, b: int) -> int { return a + b }\n\
fn call_direct() -> any { return pcall(target, 1, 2) }\n\
fn call_spread(args: array) -> any { return pcall(target, ...args) }\n\
fn call_zero() -> any { return pcall() }\n\
fn call_shadow() -> int {\n\
    let pcall = fn(x: int) -> int = x\n\
    return pcall(1)\n\
}\n",
        )
        .expect("pcall source parses"),
    )
    .expect("pcall source compiles");

    let direct = compiled.function("call_direct").expect("call_direct");
    assert_eq!(direct.pcalls.len(), 1);
    let pcall = &direct.pcalls[0];
    assert_eq!(pcall.kind, PcallKind::Pcall);
    assert!(pcall.callee.is_some());
    assert_eq!(pcall.arguments.len(), 2);
    assert_eq!(pcall.steps.len(), 3);
    assert!(matches!(pcall.steps[0], CallStep::EvaluateCallee));
    assert!(direct.calls.is_empty());

    let spread = compiled.function("call_spread").expect("call_spread");
    assert_eq!(spread.pcalls.len(), 1);
    assert_eq!(spread.pcalls[0].kind, PcallKind::PcallArr);
    assert_eq!(spread.pcalls[0].arguments.len(), 1);
    assert!(spread.pcalls[0].arguments[0].spread);

    let zero = compiled.function("call_zero").expect("call_zero");
    assert_eq!(zero.pcalls.len(), 1);
    assert!(zero.pcalls[0].callee.is_none());
    assert!(zero.pcalls[0].arguments.is_empty());
    assert_eq!(zero.pcalls[0].kind, PcallKind::Pcall);

    let shadow = compiled.function("call_shadow").expect("call_shadow");
    assert!(shadow.pcalls.is_empty());
    assert_eq!(shadow.calls.len(), 1);
    assert!(shadow.binding("pcall").is_some());

    for source in [
        "let f = pcall\n",
        "fn f() -> any { return pcall }\n",
        "fn f() { pcall = 1 }\n",
    ] {
        let error = compile_module(&parse_module(source).expect("value source parses"))
            .expect_err("pcall as value must fail");
        assert_eq!(error.status, ElaraStatus::ErrSyntax, "source={source}");
        assert_eq!(
            error.message, "pcall is a compiler intrinsic and cannot be used as a value",
            "source={source}"
        );
    }

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let mut context = PcallContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let mut callee_header = GcHeader::new(ObjType::Closure, 0);
    let callee = function_value(&mut callee_header);
    let calls = Rc::new(RefCell::new(Vec::new()));
    let outcome = Rc::new(RefCell::new(Ok(Value::from_i48(42))));
    let mut invoke = {
        let calls = Rc::clone(&calls);
        let outcome = Rc::clone(&outcome);
        move |callee: Value, args: &[Value]| -> Result<Value, RaisedError> {
            calls.borrow_mut().push((callee, args.to_vec()));
            outcome.borrow().clone()
        }
    };

    let success = protected_call(
        Some(callee),
        &[Value::from_i48(1), Value::from_i48(2)],
        &mut context,
        &mut invoke,
    )
    .expect("protected success");
    let values = tuple_values(success);
    assert_eq!(values, [Value::TRUE, Value::from_i48(42)]);
    assert_eq!(
        calls.borrow().last().cloned(),
        Some((callee, vec![Value::from_i48(1), Value::from_i48(2)]))
    );

    *outcome.borrow_mut() = Err(RaisedError::payload(Value::from_i48(99)));
    let failure = protected_call(Some(callee), &[], &mut context, &mut invoke)
        .expect("protected runtime error is caught");
    assert_eq!(tuple_values(failure), [Value::FALSE, Value::from_i48(99)]);

    for _ in 0..256 {
        *outcome.borrow_mut() = Ok(Value::from_i48(1));
        let result =
            protected_call(Some(callee), &[], &mut context, &mut invoke).expect("repeated pcall");
        assert_eq!(tuple_values(result), [Value::TRUE, Value::from_i48(1)]);
    }

    let non_callable = protected_call(Some(Value::from_i48(1)), &[], &mut context, &mut invoke)
        .expect_err("non-callable pcall target raises");
    assert_eq!(non_callable.status, ElaraStatus::ErrRuntime);
    assert_eq!(
        non_callable.message,
        "Attempt to call a non-function value (int)"
    );
    assert_eq!(
        string_bytes(non_callable.payload),
        b"Attempt to call a non-function value (int)"
    );

    let arity = protected_call(None, &[], &mut context, &mut invoke)
        .expect_err("pcall without function raises");
    assert_eq!(arity.status, ElaraStatus::ErrRuntime);
    assert_eq!(arity.message, "pcall expects at least 1 argument");
    assert_eq!(
        string_bytes(arity.payload),
        b"pcall expects at least 1 argument"
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}

pub fn pcall_on_success_preserves_nil_and_tuple_return_values() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let mut context = PcallContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let mut callee_header = GcHeader::new(ObjType::Closure, 0);
    let callee = function_value(&mut callee_header);
    let outcome = Rc::new(RefCell::new(Ok(Value::NIL)));
    let mut invoke = {
        let outcome = Rc::clone(&outcome);
        move |_: Value, _: &[Value]| -> Result<Value, RaisedError> { outcome.borrow().clone() }
    };

    let nil_result =
        protected_call(Some(callee), &[], &mut context, &mut invoke).expect("pcall nil success");
    assert_eq!(tuple_values(nil_result), [Value::TRUE, Value::NIL]);

    let inner = ObjTuple::from_values(
        &mut *context.alloc,
        &mut *context.all_objects,
        context.gc_color,
        &[Value::from_i48(1), Value::from_i48(2)],
    )
    .expect("inner tuple");
    let inner_value = Value::from_obj(inner.cast::<GcHeader>(), ObjType::Tuple);
    *outcome.borrow_mut() = Ok(inner_value);
    let tuple_result =
        protected_call(Some(callee), &[], &mut context, &mut invoke).expect("pcall tuple success");
    let outer = tuple_values(tuple_result);
    assert_eq!(outer.len(), 2);
    assert_eq!(outer[0], Value::TRUE);
    assert_eq!(outer[1], inner_value);
    assert_eq!(
        tuple_values(outer[1]),
        [Value::from_i48(1), Value::from_i48(2)]
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
