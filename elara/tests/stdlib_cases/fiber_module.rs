use core::ptr::{NonNull, null_mut};
use std::cell::RefCell;
use std::rc::Rc;

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::stdlib::FiberModule;
use elara::value::{GcHeader, InternPool, ObjTuple, ObjType, Value};
use elara::vm::{
    CallFrame, FRAME_FLAG_C_BOUNDARY, FiberContext, FiberError, FiberRuntime, FiberStep, ObjFiber,
    RaisedError,
};

use super::support::{cleanup_objects, string_bytes};

fn function_value(header: &mut GcHeader) -> Value {
    Value::from_obj(
        NonNull::new(&raw mut *header).expect("non-null"),
        ObjType::Closure,
    )
}

fn tuple_values(value: Value) -> Vec<Value> {
    assert!(value.is_obj_type(ObjType::Tuple));
    // SAFETY: The value tag was verified as ObjType::Tuple and points to a
    // live immutable ObjTuple.
    unsafe { (*value.as_obj().cast::<ObjTuple>()).values().to_vec() }
}

fn assert_error<T: core::fmt::Debug>(result: Result<T, FiberError>, message: &str) {
    let error = result.expect_err("expected fiber error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

pub fn fiber_module_functions_match_yield_keyword_and_status_strings() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let mut context = FiberContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let mut runtime = FiberRuntime::new(&mut context).expect("fiber runtime");
    let module = FiberModule::new();
    let i = Value::from_i48;

    let mut zero_header = GcHeader::new(ObjType::Closure, 0);
    let zero_fn = function_value(&mut zero_header);
    let mut one_header = GcHeader::new(ObjType::Closure, 0);
    let one_fn = function_value(&mut one_header);
    let mut two_header = GcHeader::new(ObjType::Closure, 0);
    let two_fn = function_value(&mut two_header);
    let mut variadic_header = GcHeader::new(ObjType::Closure, 0);
    let variadic_fn = function_value(&mut variadic_header);
    let mut signature = |value: Value| -> (u8, bool) {
        let pointer = value.as_obj() as usize;
        if pointer == zero_fn.as_obj() as usize {
            (0, false)
        } else if pointer == one_fn.as_obj() as usize {
            (1, false)
        } else if pointer == two_fn.as_obj() as usize {
            (2, false)
        } else if pointer == variadic_fn.as_obj() as usize {
            (0, true)
        } else {
            (0, false)
        }
    };

    assert_error(
        module.create(&mut runtime, &mut context, &[], &mut signature),
        "fiber.create expects 1 argument",
    );
    assert_error(
        module.create(
            &mut runtime,
            &mut context,
            &[zero_fn, one_fn],
            &mut signature,
        ),
        "fiber.create expects 1 argument",
    );
    assert_error(
        module.create(&mut runtime, &mut context, &[i(1)], &mut signature),
        "fiber.create expects a function",
    );
    for invalid in [two_fn, variadic_fn] {
        assert_error(
            module.create(&mut runtime, &mut context, &[invalid], &mut signature),
            "fiber function must take zero or one parameter",
        );
    }

    let root = runtime.root_fiber();
    let suspended = module
        .create(&mut runtime, &mut context, &[zero_fn], &mut signature)
        .expect("create zero-param fiber");
    assert_eq!(
        string_bytes(
            module
                .status(&runtime, &[suspended])
                .expect("suspended status")
        ),
        b"suspended"
    );
    assert_eq!(
        string_bytes(module.status(&runtime, &[root]).expect("root status")),
        b"running"
    );
    assert_error(
        module.status(&runtime, &[]),
        "fiber.status expects 1 argument",
    );
    assert_error(
        module.status(&runtime, &[i(1)]),
        "fiber.status expects a fiber",
    );

    let calls = Rc::new(RefCell::new(Vec::new()));
    let mut invoke = {
        let calls = Rc::clone(&calls);
        move |callee: Value, args: &[Value]| -> Result<Value, RaisedError> {
            calls.borrow_mut().push((callee, args.to_vec()));
            Ok(args.first().copied().unwrap_or(Value::NIL))
        }
    };
    assert_error(
        module.resume(&mut runtime, &mut context, &[], &mut invoke),
        "fiber.resume expects 1 or 2 arguments",
    );
    assert_error(
        module.resume(
            &mut runtime,
            &mut context,
            &[suspended, i(1), i(2)],
            &mut invoke,
        ),
        "fiber.resume expects 1 or 2 arguments",
    );
    assert_error(
        module.resume(&mut runtime, &mut context, &[i(1)], &mut invoke),
        "fiber.resume expects a fiber",
    );

    let resumed = module
        .resume(&mut runtime, &mut context, &[suspended], &mut invoke)
        .expect("resume zero-param fiber");
    assert_eq!(tuple_values(resumed), [Value::TRUE, Value::NIL]);
    assert_eq!(calls.borrow().as_slice(), [(zero_fn, Vec::new())]);
    assert_eq!(
        string_bytes(module.status(&runtime, &[suspended]).expect("dead status")),
        b"dead"
    );
    assert_error(
        module.resume(&mut runtime, &mut context, &[suspended], &mut invoke),
        "Cannot resume non-suspended fiber",
    );

    calls.borrow_mut().clear();
    let one_fiber = module
        .create(&mut runtime, &mut context, &[one_fn], &mut signature)
        .expect("create one-param fiber");
    let resumed = module
        .resume(&mut runtime, &mut context, &[one_fiber, i(9)], &mut invoke)
        .expect("resume one-param fiber");
    assert_eq!(tuple_values(resumed), [Value::TRUE, i(9)]);
    assert_eq!(calls.borrow().as_slice(), [(one_fn, vec![i(9)])]);

    let failing = module
        .create(&mut runtime, &mut context, &[one_fn], &mut signature)
        .expect("create failing fiber");
    let payload = i(77);
    let mut fail_invoke = |_: Value, _: &[Value]| -> Result<Value, RaisedError> {
        Err(RaisedError::runtime("fiber boom", payload))
    };
    let caught = module
        .resume(
            &mut runtime,
            &mut context,
            &[failing, i(1)],
            &mut fail_invoke,
        )
        .expect("caught child error");
    assert_eq!(tuple_values(caught), [Value::FALSE, payload]);
    assert_eq!(
        string_bytes(module.status(&runtime, &[failing]).expect("failed dead")),
        b"dead"
    );

    let yielding = module
        .create(&mut runtime, &mut context, &[one_fn], &mut signature)
        .expect("create yielding fiber");
    let token = runtime
        .begin_resume(yielding, i(1))
        .expect("begin yielding fiber");
    let step = module
        .yield_(&mut runtime, &[i(11)])
        .expect("fiber.yield in child");
    assert_eq!(step, FiberStep::Yield(i(11)));
    let yielded = runtime
        .finish_step(&mut context, token, Ok(step))
        .expect("child yield");
    assert_eq!(tuple_values(yielded), [Value::TRUE, i(11)]);
    assert_eq!(
        string_bytes(
            module
                .status(&runtime, &[yielding])
                .expect("suspended yield")
        ),
        b"suspended"
    );

    let root_step = module
        .yield_(&mut runtime, &[i(12)])
        .expect("root fiber.yield");
    assert_eq!(root_step, FiberStep::Yield(i(12)));
    assert_eq!(
        string_bytes(module.status(&runtime, &[root]).expect("root suspended")),
        b"suspended"
    );
    assert_eq!(runtime.resume_root(i(13)).expect("resume root"), i(13));
    assert_eq!(
        string_bytes(module.status(&runtime, &[root]).expect("root running")),
        b"running"
    );
    assert_eq!(
        module
            .yield_(&mut runtime, &[])
            .expect("default yield value"),
        FiberStep::Yield(Value::NIL)
    );
    runtime.resume_root(Value::NIL).expect("resume root again");
    assert_error(
        module.yield_(&mut runtime, &[i(1), i(2)]),
        "fiber.yield expects 0 or 1 argument",
    );

    let root_pointer = root.as_obj().cast::<ObjFiber>();
    // SAFETY: `root_pointer` is a live ObjFiber.
    unsafe {
        (*root_pointer)
            .push_frame(
                CallFrame {
                    flags: FRAME_FLAG_C_BOUNDARY,
                    ..CallFrame::EMPTY
                },
                &mut *context.alloc,
            )
            .expect("push root boundary frame");
    }
    assert_error(
        module.yield_(&mut runtime, &[i(1)]),
        "Cannot yield across C-FFI call boundary",
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
