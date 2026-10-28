use core::mem::size_of;
use core::ptr::null_mut;

use elara::compiler::{ObjProto, UpvalDesc};
use elara::gc::GcAllocator;
use elara::value::{GcHeader, ObjType, Value};
use elara::vm::{CallFrame, ObjClosure, ObjFiber, ObjUpvalue};

fn empty_proto(upvalues: &[UpvalDesc]) -> ObjProto {
    ObjProto {
        header: GcHeader::new(ObjType::Proto, 0),
        code: null_mut(),
        ic_slots: null_mut(),
        constants: null_mut(),
        protos: null_mut(),
        upvalues: upvalues.as_ptr() as *mut UpvalDesc,
        line_runs: null_mut(),
        source_name: null_mut(),
        name: null_mut(),
        code_count: 0,
        code_capacity: 0,
        line_run_count: 0,
        line_run_capacity: 0,
        const_count: 0,
        const_capacity: 0,
        proto_count: 0,
        proto_capacity: 0,
        num_params: 0,
        is_vararg: 0,
        max_stack_size: 4,
        upvalue_count: upvalues.len() as u8,
        flags: 0,
    }
}

pub(super) fn cleanup(alloc: &mut GcAllocator, all_objects: *mut GcHeader) {
    // SAFETY: Every object on `all_objects` was allocated through `alloc` by
    // the fiber/closure/upvalue constructors and owns initialized buffers.
    unsafe {
        let mut current = all_objects;
        while !current.is_null() {
            let next = (*current).next;
            match (*current).obj_type {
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
                ObjType::Closure => {
                    let closure = current.cast::<ObjClosure>();
                    if !(*closure).upvalues.is_null() {
                        alloc.free_bytes(
                            (*closure).upvalues.cast::<u8>(),
                            (*closure).upvalue_count as usize * size_of::<*mut ObjUpvalue>(),
                        );
                    }
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjClosure>());
                }
                ObjType::Upvalue => {
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjUpvalue>());
                }
                _ => {}
            }
            current = next;
        }
    }
    assert_eq!(alloc.bytes_allocated, 0);
}

pub fn two_closures_capturing_same_local_share_mutations_before_and_after_return() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let fiber_ptr = ObjFiber::new(&mut alloc, &mut all_objects, 0).expect("fiber");
    // SAFETY: `fiber_ptr` is a live ObjFiber with a 64-slot stack.
    let fiber = unsafe { &mut *fiber_ptr.as_ptr() };
    unsafe {
        *fiber.stack.add(5) = Value::from_i48(10);
        *fiber.stack.add(7) = Value::from_i48(20);
    }

    let local_desc = [UpvalDesc {
        index: 3,
        is_local: 1,
        is_const: 0,
        reserved: 0,
    }];
    let other_desc = [UpvalDesc {
        index: 5,
        is_local: 1,
        is_const: 0,
        reserved: 0,
    }];
    let inherited_desc = [UpvalDesc {
        index: 0,
        is_local: 0,
        is_const: 0,
        reserved: 0,
    }];
    let mut local_proto = empty_proto(&local_desc);
    let mut other_proto = empty_proto(&other_desc);
    let mut inherited_proto = empty_proto(&inherited_desc);

    let first = unsafe {
        fiber.capture_closure(
            &raw mut local_proto,
            null_mut(),
            2,
            &mut alloc,
            &mut all_objects,
            0,
        )
    }
    .expect("first closure");
    let second = unsafe {
        fiber.capture_closure(
            &raw mut local_proto,
            null_mut(),
            2,
            &mut alloc,
            &mut all_objects,
            0,
        )
    }
    .expect("second closure");
    let third = unsafe {
        fiber.capture_closure(
            &raw mut other_proto,
            null_mut(),
            2,
            &mut alloc,
            &mut all_objects,
            0,
        )
    }
    .expect("third closure");
    let inherited = unsafe {
        fiber.capture_closure(
            &raw mut inherited_proto,
            first,
            2,
            &mut alloc,
            &mut all_objects,
            0,
        )
    }
    .expect("inherited closure");

    // SAFETY: Closures own one upvalue pointer each and were just allocated.
    let shared_cell = unsafe { *(*first).upvalues };
    assert!(!shared_cell.is_null());
    assert_eq!(shared_cell, unsafe { *(*second).upvalues });
    assert_eq!(shared_cell, unsafe { *(*inherited).upvalues });
    assert_ne!(shared_cell, unsafe { *(*third).upvalues });
    assert_eq!(fiber.open_upvalues, unsafe { *(*third).upvalues });
    // SAFETY: The open list is sorted descending by stack index.
    unsafe {
        assert_eq!((*fiber.open_upvalues).stack_idx, 7);
        assert_eq!((*((*fiber.open_upvalues).next_open)).stack_idx, 5);
    }

    // SAFETY: The shared cell points at stack slot 5.
    unsafe {
        assert_eq!((*shared_cell).location, fiber.stack.add(5));
        assert_eq!(*(*shared_cell).location, Value::from_i48(10));
        *fiber.stack.add(5) = Value::from_i48(30);
        assert_eq!(*(*shared_cell).location, Value::from_i48(30));
        *(*shared_cell).location = Value::from_i48(40);
        assert_eq!(*fiber.stack.add(5), Value::from_i48(40));
    }

    fiber.close_upvalues();
    // SAFETY: The closed cell migrated its value to the heap cell storage.
    unsafe {
        assert_eq!((*shared_cell).closed, Value::from_i48(40));
        assert_eq!((*shared_cell).stack_idx, ObjUpvalue::CLOSED_STACK_IDX);
        assert_eq!((*shared_cell).location, &raw mut (*shared_cell).closed);
        assert!((*shared_cell).next_open.is_null());
        assert!(fiber.open_upvalues.is_null());
        *(*shared_cell).location = Value::from_i48(50);
        assert_eq!((*shared_cell).closed, Value::from_i48(50));
        assert_eq!(*fiber.stack.add(5), Value::from_i48(40));
    }
    assert_eq!(shared_cell, unsafe { *(*second).upvalues });
    assert_eq!(shared_cell, unsafe { *(*inherited).upvalues });

    cleanup(&mut alloc, all_objects);
}

pub fn close_upvalues_from_migrates_open_cells_to_heap_and_is_idempotent() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let fiber_ptr = ObjFiber::new(&mut alloc, &mut all_objects, 0).expect("fiber");
    // SAFETY: `fiber_ptr` is a live ObjFiber with a 64-slot stack.
    let fiber = unsafe { &mut *fiber_ptr.as_ptr() };
    unsafe {
        *fiber.stack.add(3) = Value::from_i48(3);
        *fiber.stack.add(5) = Value::from_i48(5);
        *fiber.stack.add(7) = Value::from_i48(7);
    }
    let cell3 = fiber
        .capture_upvalue(3, &mut alloc, &mut all_objects, 0)
        .expect("cell3");
    let cell5 = fiber
        .capture_upvalue(5, &mut alloc, &mut all_objects, 0)
        .expect("cell5");
    let cell7 = fiber
        .capture_upvalue(7, &mut alloc, &mut all_objects, 0)
        .expect("cell7");
    assert_eq!(fiber.open_upvalues, cell7);

    fiber.close_upvalues_from(5);
    // SAFETY: All cells are live; slot 3 remains open while 5 and 7 migrate.
    unsafe {
        assert_eq!(fiber.open_upvalues, cell3);
        assert_eq!((*cell5).closed, Value::from_i48(5));
        assert_eq!((*cell5).stack_idx, ObjUpvalue::CLOSED_STACK_IDX);
        assert_eq!((*cell5).location, &raw mut (*cell5).closed);
        assert!((*cell5).next_open.is_null());
        assert_eq!((*cell7).closed, Value::from_i48(7));
        assert_eq!((*cell7).stack_idx, ObjUpvalue::CLOSED_STACK_IDX);
        assert_eq!((*cell3).stack_idx, 3);
        assert_eq!((*cell3).location, fiber.stack.add(3));
    }

    // SAFETY: Mutating the old stack slot no longer affects the closed cell,
    // and mutating the closed cell does not touch the stack slot.
    unsafe {
        *fiber.stack.add(5) = Value::from_i48(55);
        assert_eq!((*cell5).closed, Value::from_i48(5));
        *(*cell5).location = Value::from_i48(60);
        assert_eq!((*cell5).closed, Value::from_i48(60));
        assert_eq!(*fiber.stack.add(5), Value::from_i48(55));
    }

    fiber.close_upvalues_from(5);
    fiber.close_upvalues_from(8);
    // SAFETY: Re-closing already closed cells is a no-op and slot 3 stays open.
    unsafe {
        assert_eq!(fiber.open_upvalues, cell3);
        assert_eq!((*cell5).closed, Value::from_i48(60));
        assert_eq!((*cell5).stack_idx, ObjUpvalue::CLOSED_STACK_IDX);
    }

    fiber.close_upvalues_from(3);
    // SAFETY: Slot 3 is now closed and further closes remain idempotent.
    unsafe {
        assert!(fiber.open_upvalues.is_null());
        assert_eq!((*cell3).closed, Value::from_i48(3));
        assert_eq!((*cell3).stack_idx, ObjUpvalue::CLOSED_STACK_IDX);
        assert_eq!((*cell3).location, &raw mut (*cell3).closed);
    }
    fiber.close_upvalues_from(0);

    cleanup(&mut alloc, all_objects);
}

pub fn nested_three_level_closures_capture_and_mutate_across_stack_realloc() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let fiber_ptr = ObjFiber::new(&mut alloc, &mut all_objects, 0).expect("fiber");
    // SAFETY: `fiber_ptr` is a live ObjFiber with a 64-slot stack.
    let fiber = unsafe { &mut *fiber_ptr.as_ptr() };
    unsafe {
        *fiber.stack.add(4) = Value::from_i48(100);
        *fiber.stack.add(9) = Value::from_i48(200);
        *fiber.stack.add(12) = Value::from_i48(300);
    }

    let level_one_desc = [UpvalDesc {
        index: 4,
        is_local: 1,
        is_const: 0,
        reserved: 0,
    }];
    let level_two_desc = [
        UpvalDesc {
            index: 0,
            is_local: 0,
            is_const: 0,
            reserved: 0,
        },
        UpvalDesc {
            index: 9,
            is_local: 1,
            is_const: 0,
            reserved: 0,
        },
    ];
    let level_three_desc = [
        UpvalDesc {
            index: 0,
            is_local: 0,
            is_const: 0,
            reserved: 0,
        },
        UpvalDesc {
            index: 12,
            is_local: 1,
            is_const: 0,
            reserved: 0,
        },
    ];
    let mut level_one_proto = empty_proto(&level_one_desc);
    let mut level_two_proto = empty_proto(&level_two_desc);
    let mut level_three_proto = empty_proto(&level_three_desc);

    let level_one = unsafe {
        fiber.capture_closure(
            &raw mut level_one_proto,
            null_mut(),
            0,
            &mut alloc,
            &mut all_objects,
            0,
        )
    }
    .expect("level one closure");
    let level_two = unsafe {
        fiber.capture_closure(
            &raw mut level_two_proto,
            level_one,
            0,
            &mut alloc,
            &mut all_objects,
            0,
        )
    }
    .expect("level two closure");
    let level_three = unsafe {
        fiber.capture_closure(
            &raw mut level_three_proto,
            level_two,
            0,
            &mut alloc,
            &mut all_objects,
            0,
        )
    }
    .expect("level three closure");

    // SAFETY: Each closure owns the expected number of upvalue pointers.
    let outer_cell = unsafe { *(*level_one).upvalues };
    let middle_local = unsafe { *(*level_two).upvalues.add(1) };
    let inner_local = unsafe { *(*level_three).upvalues.add(1) };
    unsafe {
        assert_eq!(outer_cell, *(*level_two).upvalues);
        assert_eq!(outer_cell, *(*level_three).upvalues);
        assert_ne!(outer_cell, middle_local);
        assert_ne!(middle_local, inner_local);
    }

    let old_stack = fiber.stack;
    fiber
        .ensure_stack(512, &mut alloc)
        .expect("stack reallocation");
    assert_ne!(fiber.stack, old_stack);
    // SAFETY: Reallocation rebases every open upvalue onto the new stack.
    unsafe {
        assert_eq!((*outer_cell).location, fiber.stack.add(4));
        assert_eq!((*middle_local).location, fiber.stack.add(9));
        assert_eq!((*inner_local).location, fiber.stack.add(12));
        assert_eq!(*(*outer_cell).location, Value::from_i48(100));
        assert_eq!(*(*middle_local).location, Value::from_i48(200));
        assert_eq!(*(*inner_local).location, Value::from_i48(300));
        *(*outer_cell).location = Value::from_i48(900);
        assert_eq!(*fiber.stack.add(4), Value::from_i48(900));
        *(*inner_local).location = Value::from_i48(301);
        assert_eq!(*fiber.stack.add(12), Value::from_i48(301));
    }

    fiber
        .ensure_stack(2048, &mut alloc)
        .expect("second stack reallocation");
    assert!(fiber.stack_capacity >= 2048);
    // SAFETY: A second reallocation also rebases all shared cells.
    unsafe {
        assert_eq!((*outer_cell).location, fiber.stack.add(4));
        assert_eq!((*middle_local).location, fiber.stack.add(9));
        assert_eq!((*inner_local).location, fiber.stack.add(12));
        assert_eq!(*(*level_one).upvalues, outer_cell);
        assert_eq!(*(*level_three).upvalues, outer_cell);
        assert_eq!(*(*outer_cell).location, Value::from_i48(900));
        assert_eq!(*(*middle_local).location, Value::from_i48(200));
        assert_eq!(*(*inner_local).location, Value::from_i48(301));
        assert_eq!(*fiber.stack.add(4), Value::from_i48(900));
    }

    cleanup(&mut alloc, all_objects);
}
