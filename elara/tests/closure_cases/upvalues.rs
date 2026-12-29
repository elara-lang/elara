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

fn cleanup(alloc: &mut GcAllocator, all_objects: *mut GcHeader) {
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
