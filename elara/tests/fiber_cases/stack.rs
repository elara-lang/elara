use core::mem::{align_of, size_of};
use core::ptr::null_mut;

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{GcHeader, ObjType, Value};
use elara::vm::{
    CallFrame, ELARA_INITIAL_FRAME_CAPACITY, ELARA_MAX_CALL_DEPTH, ELARA_MAX_STACK_SLOTS,
    ELARA_MIN_STACK_SLOTS, FiberStatus, ObjFiber, ObjUpvalue,
};

pub fn fiber_stack_and_frame_limits_raise_fiber_stack_overflow() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let fiber_ptr = ObjFiber::new(&mut alloc, &mut all_objects, 0).expect("fiber allocation");
    // SAFETY: `fiber_ptr` was allocated through `alloc` and linked into
    // `all_objects` above.
    let fiber = unsafe { &mut *fiber_ptr.as_ptr() };
    assert_eq!(fiber.header.obj_type, ObjType::Fiber);
    assert_eq!(fiber.status, FiberStatus::Suspended);
    assert_eq!(fiber.stack_capacity as usize, ELARA_MIN_STACK_SLOTS);
    assert_eq!(fiber.frame_capacity as usize, ELARA_INITIAL_FRAME_CAPACITY);
    assert_eq!(fiber.stack_top, 0);
    assert_eq!(fiber.open_top, 0);
    assert_eq!(fiber.frame_count, 0);
    assert!(fiber.open_upvalues.is_null());
    assert!(fiber.caller.is_null());
    assert_eq!(fiber.resume_value, Value::NIL);
    assert_eq!(fiber.resume_has_value, 0);
    assert!(fiber.gclist.is_null());
    assert_eq!(align_of::<ObjFiber>(), 8);

    // SAFETY: The fiber owns a stack with `ELARA_MIN_STACK_SLOTS` slots.
    unsafe {
        *fiber.stack.add(3) = Value::from_i48(33);
        *fiber.stack.add(40) = Value::from_i48(44);
    }
    let mut up_high = ObjUpvalue {
        header: GcHeader::new(ObjType::Upvalue, 0),
        // SAFETY: Slot 40 is within the initial fiber stack.
        location: unsafe { fiber.stack.add(40) },
        closed: Value::NIL,
        next_open: null_mut(),
        stack_idx: 40,
        reserved: 0,
    };
    let mut up_low = ObjUpvalue {
        header: GcHeader::new(ObjType::Upvalue, 0),
        // SAFETY: Slot 3 is within the initial fiber stack.
        location: unsafe { fiber.stack.add(3) },
        closed: Value::NIL,
        next_open: null_mut(),
        stack_idx: 3,
        reserved: 0,
    };
    up_high.next_open = &raw mut up_low;
    fiber.open_upvalues = &raw mut up_high;

    fiber.ensure_stack(100, &mut alloc).expect("stack grows");
    assert_eq!(fiber.stack_capacity as usize, 128);
    // SAFETY: The grown stack preserves the original slots and initializes
    // newly allocated slots to nil.
    unsafe {
        assert_eq!(*fiber.stack.add(3), Value::from_i48(33));
        assert_eq!(*fiber.stack.add(40), Value::from_i48(44));
        assert_eq!(*fiber.stack.add(64), Value::NIL);
        assert_eq!(up_high.location, fiber.stack.add(40));
        assert_eq!(up_low.location, fiber.stack.add(3));
        assert_eq!(*up_high.location, Value::from_i48(44));
        assert_eq!(*up_low.location, Value::from_i48(33));
    }

    fiber.ensure_frames(10, &mut alloc).expect("frames grow");
    assert_eq!(fiber.frame_capacity, 16);
    fiber
        .push_frame(
            CallFrame {
                base_idx: 5,
                func_idx: 2,
                ..CallFrame::EMPTY
            },
            &mut alloc,
        )
        .expect("push frame");
    assert_eq!(fiber.frame_count, 1);
    // SAFETY: `frames` owns at least one initialized frame.
    unsafe {
        assert_eq!((*fiber.frames).base_idx, 5);
        assert_eq!((*fiber.frames).func_idx, 2);
    }
    let popped = fiber.pop_frame().expect("pop frame");
    assert_eq!(popped.base_idx, 5);
    assert_eq!(fiber.frame_count, 0);

    for index in 0..ELARA_MAX_CALL_DEPTH {
        fiber
            .push_frame(
                CallFrame {
                    base_idx: index as u32,
                    ..CallFrame::EMPTY
                },
                &mut alloc,
            )
            .expect("frame within limit");
    }
    assert_eq!(fiber.frame_count as usize, ELARA_MAX_CALL_DEPTH);
    assert_eq!(fiber.frame_capacity as usize, ELARA_MAX_CALL_DEPTH);
    let error = fiber
        .push_frame(CallFrame::EMPTY, &mut alloc)
        .expect_err("frame overflow");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "Fiber stack overflow");
    // SAFETY: The frame array owns `ELARA_MAX_CALL_DEPTH` initialized frames.
    unsafe {
        assert_eq!((*fiber.frames).base_idx, 0);
        assert_eq!((*fiber.frames.add(ELARA_MAX_CALL_DEPTH - 1)).base_idx, 1023);
    }

    let error = fiber
        .ensure_stack(ELARA_MAX_STACK_SLOTS + 1, &mut alloc)
        .expect_err("stack overflow");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "Fiber stack overflow");
    assert_eq!(fiber.stack_capacity as usize, 128);
    fiber
        .ensure_stack(ELARA_MAX_STACK_SLOTS, &mut alloc)
        .expect("maximum stack capacity is allowed");
    assert_eq!(fiber.stack_capacity as usize, ELARA_MAX_STACK_SLOTS);

    // SAFETY: Every object on `all_objects` is an ObjFiber allocated through
    // `alloc`; stack and frame buffers are freed before the fiber header.
    unsafe {
        let mut current = all_objects;
        while !current.is_null() {
            let next = (*current).next;
            if (*current).obj_type == ObjType::Fiber {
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
            current = next;
        }
    }
    assert_eq!(alloc.bytes_allocated, 0);
}
