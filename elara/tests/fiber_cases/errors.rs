use core::ptr::null_mut;
use std::cell::RefCell;
use std::rc::Rc;

use elara::compiler::DeferFailure;
use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{GcHeader, InternPool, ObjType, Value};
use elara::vm::{
    CallFrame, FRAME_FLAG_C_BOUNDARY, FiberContext, FiberRuntime, FiberStep, ObjFiber, ObjUpvalue,
    RaisedError,
};

use super::support::{cleanup_objects, function_value, string_bytes, tuple_values};

pub fn fiber_resume_returns_true_on_yield_or_return_and_false_on_caught_error() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let mut context = FiberContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let mut runtime = FiberRuntime::new(&mut context).expect("fiber runtime");
    let root = runtime.root_fiber();

    let mut callable_header = GcHeader::new(ObjType::Closure, 0);
    let callable = function_value(&mut callable_header);
    let fiber = runtime
        .create(&mut context, callable, 1, false)
        .expect("create fiber");
    let outcome = Rc::new(RefCell::new(Ok(FiberStep::Yield(Value::from_i48(7)))));
    let mut step_invoke = {
        let outcome = Rc::clone(&outcome);
        move |_: Value, _: &[Value]| outcome.borrow().clone()
    };
    let yielded = runtime
        .resume_step(&mut context, fiber, Value::from_i48(1), &mut step_invoke)
        .expect("yield resume");
    assert_eq!(tuple_values(yielded), [Value::TRUE, Value::from_i48(7)]);
    assert_eq!(
        string_bytes(runtime.status(fiber).expect("status")),
        b"suspended"
    );
    assert_eq!(
        string_bytes(runtime.status(root).expect("root status")),
        b"running"
    );

    *outcome.borrow_mut() = Ok(FiberStep::Return(Value::from_i48(9)));
    let returned = runtime
        .resume_step(&mut context, fiber, Value::from_i48(2), &mut step_invoke)
        .expect("return resume");
    assert_eq!(tuple_values(returned), [Value::TRUE, Value::from_i48(9)]);
    assert_eq!(
        string_bytes(runtime.status(fiber).expect("status")),
        b"dead"
    );

    let mut defer_header = GcHeader::new(ObjType::Closure, 0);
    let defer_closure = function_value(&mut defer_header);
    let err_fiber = runtime
        .create(&mut context, callable, 1, false)
        .expect("create error fiber");
    let token = runtime
        .begin_resume(err_fiber, Value::from_i48(11))
        .expect("begin error resume");
    runtime.push_block_defer(defer_closure);

    let fiber_ptr = err_fiber.as_obj().cast::<ObjFiber>();
    // SAFETY: `fiber_ptr` is a live ObjFiber with a 64-slot stack.
    unsafe {
        *(*fiber_ptr).stack.add(3) = Value::from_i48(88);
    }
    let mut upvalue = ObjUpvalue {
        header: GcHeader::new(ObjType::Upvalue, 0),
        // SAFETY: Slot 3 is within the fiber's initial stack.
        location: unsafe { (*fiber_ptr).stack.add(3) },
        closed: Value::NIL,
        next_open: null_mut(),
        stack_idx: 3,
        reserved: 0,
    };
    // SAFETY: `fiber_ptr` is live; the upvalue points at its stack slot.
    unsafe {
        (*fiber_ptr).open_upvalues = &raw mut upvalue;
    }

    let defer_calls = Rc::new(RefCell::new(Vec::new()));
    let mut defer_invoke = {
        let calls = Rc::clone(&defer_calls);
        move |callee: Value, args: &[Value]| -> Result<Value, DeferFailure> {
            calls.borrow_mut().push((callee, args.to_vec()));
            Ok(Value::NIL)
        }
    };
    let error_value = Value::from_i48(77);
    let caught = runtime
        .finish_step_with_defers(
            &mut context,
            token,
            Err(RaisedError::runtime("fiber boom", error_value)),
            &mut defer_invoke,
        )
        .expect("catchable error returns tuple");
    assert_eq!(tuple_values(caught), [Value::FALSE, error_value]);
    assert_eq!(defer_calls.borrow().len(), 1);
    assert_eq!(defer_calls.borrow()[0].0, defer_closure);
    assert!(defer_calls.borrow()[0].1.is_empty());
    assert_eq!(upvalue.closed, Value::from_i48(88));
    assert_eq!(upvalue.stack_idx, ObjUpvalue::CLOSED_STACK_IDX);
    assert!(core::ptr::eq(upvalue.location, &upvalue.closed));
    assert!(upvalue.next_open.is_null());
    // SAFETY: `fiber_ptr` is live and its open upvalue list was cleared.
    assert!(unsafe { (*fiber_ptr).open_upvalues.is_null() });
    assert_eq!(
        string_bytes(runtime.status(err_fiber).expect("status")),
        b"dead"
    );
    assert_eq!(
        string_bytes(runtime.status(root).expect("root status")),
        b"running"
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}

pub fn non_catchable_limits_unwind_fibers_to_host_and_dead_fibers_cannot_resume() {
    for status in [ElaraStatus::ErrGas, ElaraStatus::ErrOom] {
        let mut alloc = GcAllocator::new();
        let mut all_objects: *mut GcHeader = null_mut();
        let mut pool = InternPool::new(1);
        let mut context = FiberContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let mut runtime = FiberRuntime::new(&mut context).expect("fiber runtime");
        let root = runtime.root_fiber();

        let mut callable_header = GcHeader::new(ObjType::Closure, 0);
        let callable = function_value(&mut callable_header);
        let fiber = runtime
            .create(&mut context, callable, 1, false)
            .expect("create fiber");
        let token = runtime
            .begin_resume(fiber, Value::NIL)
            .expect("begin resume");

        let mut defer_header = GcHeader::new(ObjType::Closure, 0);
        let defer_closure = function_value(&mut defer_header);
        runtime.push_block_defer(defer_closure);

        let fiber_ptr = fiber.as_obj().cast::<ObjFiber>();
        // SAFETY: `fiber_ptr` is a live ObjFiber with a 64-slot stack.
        unsafe {
            *(*fiber_ptr).stack.add(2) = Value::from_i48(55);
        }
        let mut upvalue = ObjUpvalue {
            header: GcHeader::new(ObjType::Upvalue, 0),
            // SAFETY: Slot 2 is within the fiber's initial stack.
            location: unsafe { (*fiber_ptr).stack.add(2) },
            closed: Value::NIL,
            next_open: null_mut(),
            stack_idx: 2,
            reserved: 0,
        };
        // SAFETY: `fiber_ptr` is live; the upvalue points at its stack slot.
        unsafe {
            (*fiber_ptr).open_upvalues = &raw mut upvalue;
        }

        let defer_calls = Rc::new(RefCell::new(0usize));
        let mut defer_invoke = {
            let calls = Rc::clone(&defer_calls);
            move |_: Value, _: &[Value]| -> Result<Value, DeferFailure> {
                *calls.borrow_mut() += 1;
                Ok(Value::NIL)
            }
        };
        let payload = Value::from_i48(123);
        let error = runtime
            .finish_step_with_defers(
                &mut context,
                token,
                Err(RaisedError::at(status, "fiber limit", payload)),
                &mut defer_invoke,
            )
            .expect_err("limit error propagates to host");
        assert_eq!(error.status, status);
        assert_eq!(error.message, "fiber limit");
        assert_eq!(error.payload, payload);
        assert_eq!(*defer_calls.borrow(), 0);
        assert_eq!(upvalue.closed, Value::from_i48(55));
        assert_eq!(upvalue.stack_idx, ObjUpvalue::CLOSED_STACK_IDX);
        assert!(upvalue.next_open.is_null());
        assert_eq!(
            string_bytes(runtime.status(fiber).expect("status")),
            b"dead"
        );
        assert_eq!(
            string_bytes(runtime.status(root).expect("root status")),
            b"dead"
        );
        assert_eq!(runtime.current_fiber().as_obj(), root.as_obj());

        let child_resume = runtime
            .begin_resume(fiber, Value::NIL)
            .expect_err("dead child cannot resume");
        assert_eq!(child_resume.status, ElaraStatus::ErrRuntime);
        assert_eq!(child_resume.message, "Cannot resume non-suspended fiber");
        let root_resume = runtime
            .begin_resume(root, Value::NIL)
            .expect_err("dead root cannot resume");
        assert_eq!(root_resume.status, ElaraStatus::ErrRuntime);
        assert_eq!(root_resume.message, "Cannot resume non-suspended fiber");

        cleanup_objects(&mut alloc, all_objects, &mut pool);
    }
}

pub fn yielding_across_c_boundary_raises_exact_error() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let mut context = FiberContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let mut runtime = FiberRuntime::new(&mut context).expect("fiber runtime");
    let root = runtime.root_fiber();

    let mut callable_header = GcHeader::new(ObjType::Closure, 0);
    let callable = function_value(&mut callable_header);
    let fiber = runtime
        .create(&mut context, callable, 1, false)
        .expect("create fiber");
    let fiber_ptr = fiber.as_obj().cast::<ObjFiber>();
    // SAFETY: `fiber_ptr` is a live ObjFiber.
    unsafe {
        (*fiber_ptr)
            .push_frame(
                CallFrame {
                    flags: FRAME_FLAG_C_BOUNDARY,
                    ..CallFrame::EMPTY
                },
                &mut *context.alloc,
            )
            .expect("push C boundary frame");
    }
    let token = runtime
        .begin_resume(fiber, Value::NIL)
        .expect("begin resume");
    let error = runtime
        .finish_step(
            &mut context,
            token,
            Ok(FiberStep::Yield(Value::from_i48(5))),
        )
        .expect_err("yield across C boundary");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "Cannot yield across C-FFI call boundary");
    assert_eq!(
        string_bytes(runtime.status(fiber).expect("status")),
        b"dead"
    );
    assert_eq!(
        string_bytes(runtime.status(root).expect("root status")),
        b"running"
    );

    let root_ptr = root.as_obj().cast::<ObjFiber>();
    // SAFETY: `root_ptr` is a live ObjFiber.
    unsafe {
        (*root_ptr)
            .push_frame(
                CallFrame {
                    flags: FRAME_FLAG_C_BOUNDARY,
                    ..CallFrame::EMPTY
                },
                &mut *context.alloc,
            )
            .expect("push root boundary frame");
    }
    let root_error = runtime
        .yield_root(Value::from_i48(6))
        .expect_err("root yield across C boundary");
    assert_eq!(root_error.status, ElaraStatus::ErrRuntime);
    assert_eq!(
        root_error.message,
        "Cannot yield across C-FFI call boundary"
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
