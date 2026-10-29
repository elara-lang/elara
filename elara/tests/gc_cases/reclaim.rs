use core::ptr::{NonNull, null_mut};

use elara::compiler::{ObjProto, UpvalDesc};
use elara::gc::GcAllocator;
use elara::stdlib::{GcContext, GcModule};
use elara::value::{
    GcHeader, InternPool, ObjArray, ObjEnum, ObjEnumType, ObjStruct, ObjStructType, ObjTable,
    ObjType, Value, VariantDesc,
};
use elara::vm::{CallFrame, ObjFiber};

use super::support::{array_from_values, cleanup_objects, long_string, table_from_entries};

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

pub fn incremental_gc_reclaims_unreachable_cycles_arrays_tables_structs_enums_and_strings_to_zero_leak()
 {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);

    let kept = long_string(&mut pool, &mut alloc, &mut all_objects, b'k');
    let root = array_from_values(&[kept], &mut alloc, &mut all_objects);
    let dead_string = long_string(&mut pool, &mut alloc, &mut all_objects, b'd');

    let cycle_array = array_from_values(&[Value::NIL], &mut alloc, &mut all_objects);
    // SAFETY: The array has one live slot; make it reference itself.
    unsafe {
        let array = cycle_array.as_obj().cast::<ObjArray>();
        *(*array).data = cycle_array;
    }

    let cycle_table = table_from_entries(
        &[(Value::from_i48(1), Value::from_i48(2))],
        &mut alloc,
        &mut all_objects,
    );
    // SAFETY: The table has one live entry with key 1; make its value the table.
    unsafe {
        let table = cycle_table.as_obj().cast::<ObjTable>();
        let capacity = (*table).mask as usize + 1;
        for slot in 0..capacity {
            let entry = (*table).entries.add(slot);
            if (*entry).key == Value::from_i48(1) {
                (*entry).value = cycle_table;
            }
        }
    }

    let struct_bytes = vec![b'S'; 80];
    let struct_name = pool
        .new_string(&mut alloc, &mut all_objects, 0, &struct_bytes)
        .expect("struct name");
    let struct_ty = ObjStructType::new(&mut alloc, &mut all_objects, 0, struct_name.as_ptr(), &[])
        .expect("struct type");
    let dead_struct =
        ObjStruct::new(&mut alloc, &mut all_objects, 0, struct_ty).expect("struct instance");
    let dead_struct_value = Value::from_obj(dead_struct.cast::<GcHeader>(), ObjType::Struct);

    let enum_bytes = vec![b'E'; 80];
    let enum_name = pool
        .new_string(&mut alloc, &mut all_objects, 0, &enum_bytes)
        .expect("enum name");
    let variants = [VariantDesc::new(null_mut(), null_mut(), 0)];
    let enum_ty = ObjEnumType::new(
        &mut alloc,
        &mut all_objects,
        0,
        enum_name.as_ptr(),
        &variants,
    )
    .expect("enum type");
    let dead_enum =
        ObjEnum::new(&mut alloc, &mut all_objects, 0, enum_ty, 0).expect("enum instance");
    let dead_enum_value = Value::from_obj(dead_enum.cast::<GcHeader>(), ObjType::Enum);

    let module_root = array_from_values(&[kept], &mut alloc, &mut all_objects);
    let error_root = array_from_values(&[kept], &mut alloc, &mut all_objects);
    let type_root = array_from_values(&[kept], &mut alloc, &mut all_objects);
    let compiler_root = array_from_values(&[kept], &mut alloc, &mut all_objects);
    let host_root = array_from_values(&[kept], &mut alloc, &mut all_objects);

    let frame_value = long_string(&mut pool, &mut alloc, &mut all_objects, b'f');
    let fiber_ptr = ObjFiber::new(&mut alloc, &mut all_objects, 0).expect("fiber");
    // SAFETY: `fiber_ptr` is a live ObjFiber with a 64-slot stack.
    let fiber = unsafe { &mut *fiber_ptr.as_ptr() };
    // SAFETY: Slot 5 is inside the fiber stack.
    unsafe {
        *fiber.stack.add(5) = frame_value;
    }
    let desc = [UpvalDesc {
        index: 5,
        is_local: 1,
        is_const: 0,
        reserved: 0,
    }];
    let mut frame_proto = empty_proto(&desc);
    let frame_closure = unsafe {
        fiber.capture_closure(
            &raw mut frame_proto,
            null_mut(),
            0,
            &mut alloc,
            &mut all_objects,
            0,
        )
    }
    .expect("frame closure");
    fiber.close_upvalues_from(5);
    // SAFETY: Clear the stack copy so only the closed cell keeps `frame_value`.
    unsafe {
        *fiber.stack.add(5) = Value::NIL;
    }
    // SAFETY: The closure owns one upvalue pointer slot.
    let closed_cell = unsafe { *(*frame_closure).upvalues };
    // SAFETY: Frame capacity covers slot 0; install a frame referencing the closure.
    unsafe {
        let mut frame = CallFrame::EMPTY;
        frame.closure = frame_closure;
        *fiber.frames = frame;
        fiber.frame_count = 1;
    }
    let fiber_value = Value::from_obj(fiber_ptr.cast::<GcHeader>(), ObjType::Fiber);
    let frame_closure_value = Value::from_obj(
        NonNull::new(frame_closure.cast::<GcHeader>()).expect("closure pointer"),
        ObjType::Closure,
    );

    let bytes_before = alloc.bytes_allocated;

    {
        let mut context = GcContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let module = GcModule::new();
        context.roots.push(root);
        context.module_roots.push(module_root);
        context.error_roots.push(error_root);
        context.type_roots.push(type_root);
        context.compiler_roots.push(compiler_root);
        context.host_roots.push(host_root);
        context.fiber_roots.push(fiber_value);

        assert_eq!(
            module
                .step(&mut context, &[Value::from_i48(0)])
                .expect("first step"),
            Value::TRUE
        );
        let mut steps = 1usize;
        while module
            .step(&mut context, &[Value::from_i48(0)])
            .expect("incremental step")
            == Value::TRUE
        {
            steps += 1;
            assert!(steps < 10_000, "cycle did not complete");
        }
        assert!(steps > 1);
        assert!(context.alloc.bytes_allocated < bytes_before);

        // SAFETY: `all_objects` is the live object list after the incremental cycle.
        let remaining: Vec<*mut GcHeader> = unsafe {
            let mut pointers = Vec::new();
            let mut current = *context.all_objects;
            while !current.is_null() {
                pointers.push(current);
                current = (*current).next;
            }
            pointers
        };
        assert!(remaining.contains(&root.as_obj()));
        assert!(remaining.contains(&kept.as_obj()));
        assert!(remaining.contains(&module_root.as_obj()));
        assert!(remaining.contains(&error_root.as_obj()));
        assert!(remaining.contains(&type_root.as_obj()));
        assert!(remaining.contains(&compiler_root.as_obj()));
        assert!(remaining.contains(&host_root.as_obj()));
        assert!(remaining.contains(&fiber_value.as_obj()));
        assert!(remaining.contains(&frame_closure_value.as_obj()));
        assert!(remaining.contains(&closed_cell.cast::<GcHeader>()));
        assert!(remaining.contains(&frame_value.as_obj()));
        assert!(!remaining.contains(&dead_string.as_obj()));
        assert!(!remaining.contains(&cycle_array.as_obj()));
        assert!(!remaining.contains(&cycle_table.as_obj()));
        assert!(!remaining.contains(&dead_struct_value.as_obj()));
        assert!(!remaining.contains(&dead_enum_value.as_obj()));
        assert!(!remaining.contains(&struct_ty.as_ptr().cast::<GcHeader>()));
        assert!(!remaining.contains(&enum_ty.as_ptr().cast::<GcHeader>()));

        context.roots.clear();
        context.module_roots.clear();
        context.error_roots.clear();
        context.type_roots.clear();
        context.compiler_roots.clear();
        context.host_roots.clear();
        context.fiber_roots.clear();
        module.collect(&mut context, &[]).expect("collect all");
        assert_eq!(context.alloc.bytes_allocated, 0);
        assert!((*context.all_objects).is_null());
    }

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
