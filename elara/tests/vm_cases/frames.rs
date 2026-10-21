use core::ptr::{null, null_mut};

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{GcHeader, InternPool, ObjType, Value};
use elara::vm::{CallFrame, ObjFiber, ObjUpvalue};

use super::support::cleanup_vm_objects;

pub fn vm_stack_growth_rebases_frames_and_open_upvalues() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let fiber_ptr = ObjFiber::new(&mut alloc, &mut all_objects, 0).expect("fiber allocation");
    // SAFETY: `fiber_ptr` was allocated through `alloc` and linked above.
    let fiber = unsafe { &mut *fiber_ptr.as_ptr() };

    // SAFETY: The fiber owns 64 stack slots initially.
    unsafe {
        *fiber.stack.add(5) = Value::from_i48(999);
        *fiber.stack.add(6) = Value::from_i48(10);
        *fiber.stack.add(7) = Value::from_i48(20);
        *fiber.stack.add(20) = Value::from_i48(888);
        *fiber.stack.add(21) = Value::from_i48(1);
        *fiber.stack.add(22) = Value::from_i48(2);
        *fiber.stack.add(23) = Value::from_i48(3);
        *fiber.stack.add(24) = Value::from_i48(4);
    }

    let fixed = fiber
        .push_fixed_call(5, 2, 2, 8, null_mut(), null(), 1, &mut alloc)
        .expect("fixed frame");
    assert_eq!(fixed.func_idx, 5);
    assert_eq!(fixed.base_idx, 6);
    assert_eq!(fixed.vararg_count, 0);
    assert_eq!(fixed.num_results, 1);
    // SAFETY: The frame's base points into the fiber stack.
    unsafe {
        assert_eq!(fiber.frame_base_ptr(0), Some(fiber.stack.add(6)));
        assert_eq!(*fiber.frame_base_ptr(0).unwrap(), Value::from_i48(10));
    }

    let arity = match fiber.push_fixed_call(5, 1, 2, 8, null_mut(), null(), 1, &mut alloc) {
        Ok(_) => panic!("fixed arity mismatch must fail"),
        Err(error) => error,
    };
    assert_eq!(arity.status, ElaraStatus::ErrRuntime);
    assert_eq!(
        arity.message,
        "Wrong number of arguments: expected 2, got 1"
    );
    assert_eq!(fiber.frame_count, 1);

    let variadic = fiber
        .push_variadic_call(20, 4, 2, 8, null_mut(), null(), 1, &mut alloc)
        .expect("variadic frame");
    assert_eq!(variadic.func_idx, 20);
    assert_eq!(variadic.base_idx, 21);
    assert_eq!(variadic.vararg_count, 2);
    // SAFETY: The variadic frame's base points into the fiber stack.
    unsafe {
        assert_eq!(fiber.frame_base_ptr(1), Some(fiber.stack.add(21)));
        assert_eq!(*fiber.stack.add(21), Value::from_i48(1));
        assert_eq!(*fiber.stack.add(22), Value::from_i48(2));
        assert_eq!(*fiber.stack.add(23), Value::from_i48(3));
        assert_eq!(*fiber.stack.add(24), Value::from_i48(4));
    }
    let variadic_arity =
        match fiber.push_variadic_call(20, 1, 2, 8, null_mut(), null(), 1, &mut alloc) {
            Ok(_) => panic!("variadic arity mismatch must fail"),
            Err(error) => error,
        };
    assert_eq!(variadic_arity.status, ElaraStatus::ErrRuntime);
    assert_eq!(
        variadic_arity.message,
        "Wrong number of arguments: expected at least 2, got 1"
    );
    assert_eq!(fiber.frame_count, 2);

    let mut upvalue_high = ObjUpvalue {
        header: GcHeader::new(ObjType::Upvalue, 0),
        // SAFETY: Slot 22 is inside the initial fiber stack.
        location: unsafe { fiber.stack.add(22) },
        closed: Value::NIL,
        next_open: null_mut(),
        stack_idx: 22,
        reserved: 0,
    };
    let mut upvalue_low = ObjUpvalue {
        header: GcHeader::new(ObjType::Upvalue, 0),
        // SAFETY: Slot 6 is inside the initial fiber stack.
        location: unsafe { fiber.stack.add(6) },
        closed: Value::NIL,
        next_open: null_mut(),
        stack_idx: 6,
        reserved: 0,
    };
    upvalue_high.next_open = &raw mut upvalue_low;
    fiber.open_upvalues = &raw mut upvalue_high;

    fiber.ensure_stack(200, &mut alloc).expect("stack growth");
    assert_eq!(fiber.stack_capacity, 256);
    // SAFETY: All frame indices and open upvalues were rebased to the new stack.
    unsafe {
        assert_eq!(fiber.frame_base_ptr(0), Some(fiber.stack.add(6)));
        assert_eq!(fiber.frame_base_ptr(1), Some(fiber.stack.add(21)));
        assert_eq!(*fiber.frame_base_ptr(0).unwrap(), Value::from_i48(10));
        assert_eq!(*fiber.frame_base_ptr(1).unwrap(), Value::from_i48(1));
        assert_eq!(upvalue_high.location, fiber.stack.add(22));
        assert_eq!(upvalue_low.location, fiber.stack.add(6));
        assert_eq!(*upvalue_high.location, Value::from_i48(2));
        assert_eq!(*upvalue_low.location, Value::from_i48(10));
        assert_eq!((*fiber.frames).func_idx, fixed.func_idx);
        assert_eq!((*fiber.frames).base_idx, fixed.base_idx);
        assert_eq!((*fiber.frames.add(1)).func_idx, variadic.func_idx);
        assert_eq!((*fiber.frames.add(1)).base_idx, variadic.base_idx);
        assert_eq!((*fiber.frames.add(1)).vararg_count, variadic.vararg_count);
    }

    fiber.ensure_frames(20, &mut alloc).expect("frame growth");
    assert_eq!(fiber.frame_capacity, 32);
    // SAFETY: Frame entries are preserved across the frames reallocation.
    unsafe {
        let first = &*fiber.frames;
        let second = &*fiber.frames.add(1);
        assert_eq!(first.func_idx, 5);
        assert_eq!(first.base_idx, 6);
        assert_eq!(second.func_idx, 20);
        assert_eq!(second.base_idx, 21);
        assert_eq!(second.vararg_count, 2);
        assert_eq!(fiber.frame_base_ptr(1), Some(fiber.stack.add(21)));
    }
    assert!(fiber.frame_base_ptr(2).is_none());
    let _ = CallFrame::fixed_call(9, null_mut(), null(), 0);

    cleanup_vm_objects(&mut alloc, all_objects, &mut pool);
}
