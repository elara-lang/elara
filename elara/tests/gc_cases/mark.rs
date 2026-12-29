use core::ptr::{NonNull, null_mut};

use elara::compiler::{ObjProto, UpvalDesc};
use elara::gc::{GC_BLACK, GC_GRAY, GC_WHITE0, GcAllocator, gc_barrier_forward};
use elara::stdlib::{GcContext, GcModule};
use elara::value::{GcHeader, InternPool, ObjType, Value};
use elara::vm::{ObjFiber, ObjUpvalue};

use super::support::{cleanup_objects, long_string};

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

pub fn gc_marks_open_and_closed_upvalues_and_their_values() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);

    let fiber_ptr = ObjFiber::new(&mut alloc, &mut all_objects, 0).expect("fiber");
    // SAFETY: `fiber_ptr` is a live ObjFiber with a 64-slot stack.
    let fiber = unsafe { &mut *fiber_ptr.as_ptr() };
    let open_main = long_string(&mut pool, &mut alloc, &mut all_objects, b'a');
    let open_extra = long_string(&mut pool, &mut alloc, &mut all_objects, b'b');
    let closed_value = long_string(&mut pool, &mut alloc, &mut all_objects, b'c');
    let dead = long_string(&mut pool, &mut alloc, &mut all_objects, b'd');
    // SAFETY: Slots 4, 7 and 9 are inside the fiber stack.
    unsafe {
        *fiber.stack.add(4) = open_main;
        *fiber.stack.add(7) = open_extra;
        *fiber.stack.add(9) = closed_value;
    }
    fiber.stack_top = 0;

    let open_four = fiber
        .capture_upvalue(4, &mut alloc, &mut all_objects, 0)
        .expect("open upvalue 4");
    let open_seven = fiber
        .capture_upvalue(7, &mut alloc, &mut all_objects, 0)
        .expect("open upvalue 7");
    let closed_desc = [UpvalDesc {
        index: 9,
        is_local: 1,
        is_const: 0,
        reserved: 0,
    }];
    let mut closed_proto = empty_proto(&closed_desc);
    let closure = unsafe {
        fiber.capture_closure(
            &raw mut closed_proto,
            null_mut(),
            0,
            &mut alloc,
            &mut all_objects,
            0,
        )
    }
    .expect("closure");
    // SAFETY: The closure owns one upvalue pointer slot.
    let closed_cell = unsafe { *(*closure).upvalues };
    fiber.close_upvalues_from(9);
    // SAFETY: Closing from slot 9 leaves lower open cells intact.
    unsafe {
        assert_eq!(fiber.open_upvalues, open_seven);
        assert_eq!((*open_seven).next_open, open_four);
        assert_eq!((*closed_cell).stack_idx, ObjUpvalue::CLOSED_STACK_IDX);
        assert_eq!((*closed_cell).closed, closed_value);
        assert_eq!((*closed_cell).location, &raw mut (*closed_cell).closed);
    }

    let fiber_value = Value::from_obj(fiber_ptr.cast::<GcHeader>(), ObjType::Fiber);
    let closure_value = Value::from_obj(
        NonNull::new(closure.cast::<GcHeader>()).expect("closure pointer"),
        ObjType::Closure,
    );
    let bytes_before = alloc.bytes_allocated;

    {
        let mut context = GcContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        context.roots.push(fiber_value);
        context.roots.push(closure_value);
        GcModule::new()
            .collect(&mut context, &[])
            .expect("collect upvalues");
        assert!(context.alloc.bytes_allocated < bytes_before);

        // SAFETY: `all_objects` is the live object list after sweeping.
        let remaining: Vec<*mut GcHeader> = unsafe {
            let mut pointers = Vec::new();
            let mut current = *context.all_objects;
            while !current.is_null() {
                pointers.push(current);
                current = (*current).next;
            }
            pointers
        };
        let live = |target: *mut GcHeader| remaining.contains(&target);
        assert!(live(fiber_ptr.as_ptr().cast::<GcHeader>()));
        assert!(live(closure.cast::<GcHeader>()));
        assert!(live(open_four.cast::<GcHeader>()));
        assert!(live(open_seven.cast::<GcHeader>()));
        assert!(live(closed_cell.cast::<GcHeader>()));
        assert!(live(open_main.as_obj()));
        assert!(live(open_extra.as_obj()));
        assert!(live(closed_value.as_obj()));
        assert!(!live(dead.as_obj()), "dead value must be swept");

        // SAFETY: The open/closed cells and captured strings survived.
        unsafe {
            assert_eq!((*open_four).stack_idx, 4);
            assert_eq!((*open_four).location, fiber.stack.add(4));
            assert_eq!(*(*open_four).location, open_main);
            assert_eq!((*open_seven).stack_idx, 7);
            assert_eq!(*(*open_seven).location, open_extra);
            assert_eq!((*closed_cell).closed, closed_value);
        }

        let barrier_child = long_string(context.pool, context.alloc, context.all_objects, b'z');
        // SAFETY: Force a black parent and white child to exercise the barrier.
        unsafe {
            (*open_four).header.gc_color = GC_BLACK;
            (*barrier_child.as_obj()).gc_color = GC_WHITE0;
        }
        // SAFETY: `open_four` is a live upvalue cell.
        unsafe {
            context.barrier_forward_upvalue(open_four, barrier_child);
        }
        // SAFETY: The barrier shades the white child gray.
        unsafe {
            assert_eq!((*barrier_child.as_obj()).gc_color, GC_GRAY);
        }

        let standalone_child = long_string(context.pool, context.alloc, context.all_objects, b'y');
        // SAFETY: Exercise the standalone forward barrier helper as well.
        unsafe {
            (*open_four).header.gc_color = GC_BLACK;
            (*standalone_child.as_obj()).gc_color = GC_WHITE0;
        }
        // SAFETY: `open_four` is a live upvalue cell.
        unsafe {
            gc_barrier_forward(open_four.cast::<GcHeader>(), standalone_child);
        }
        // SAFETY: The standalone helper also shades the white child gray.
        unsafe {
            assert_eq!((*standalone_child.as_obj()).gc_color, GC_GRAY);
        }
    }

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
