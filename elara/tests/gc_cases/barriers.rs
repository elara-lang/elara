use core::ptr::null_mut;

use elara::gc::{GC_BLACK, GC_GRAY, GC_WHITE0, GcAllocator, gc_barrier_back_val};
use elara::stdlib::{GcContext, GcModule, GcPhase};
use elara::value::{
    FieldDesc, GcHeader, InternPool, ObjStruct, ObjStructType, ObjType, Value, array_get,
    array_set, table_contains, table_from_entries, table_set, table_set_metatable,
};
use elara::vm::ObjFiber;

use super::support::{array_from_values, cleanup_objects, long_string};

fn advance_to_atomic(context: &mut GcContext<'_>, module: &GcModule) {
    let mut steps = 0usize;
    while context.phase != GcPhase::Atomic && context.phase != GcPhase::Pause {
        module
            .step(context, &[Value::from_i48(0)])
            .expect("step to atomic");
        steps += 1;
        assert!(steps < 10_000, "cycle did not reach atomic");
    }
    assert_eq!(context.phase, GcPhase::Atomic);
}

fn finish_cycle(context: &mut GcContext<'_>, module: &GcModule) {
    let mut steps = 0usize;
    while module
        .step(context, &[Value::from_i48(1_000_000)])
        .expect("finish step")
        == Value::TRUE
    {
        steps += 1;
        assert!(steps < 10_000, "cycle did not finish");
    }
    assert_eq!(context.phase, GcPhase::Pause);
}

pub fn backward_barriers_protect_white_values_written_into_black_arrays_tables_and_structs() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);

    let array_holder = array_from_values(&[], &mut alloc, &mut all_objects);
    let table_holder =
        table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("holder table");
    let field_name_bytes = vec![b'f'; 80];
    let field_name = pool
        .new_string(&mut alloc, &mut all_objects, 0, &field_name_bytes)
        .expect("field name");
    let fields = [FieldDesc::new(field_name.as_ptr(), null_mut())];
    let struct_ty = ObjStructType::new(
        &mut alloc,
        &mut all_objects,
        0,
        field_name.as_ptr(),
        &fields,
    )
    .expect("struct type");
    let struct_instance =
        ObjStruct::new(&mut alloc, &mut all_objects, 0, struct_ty).expect("struct");
    let struct_holder = Value::from_obj(struct_instance.cast::<GcHeader>(), ObjType::Struct);

    let child_array = array_from_values(&[Value::from_i48(7)], &mut alloc, &mut all_objects);
    let child_table = table_from_entries(
        &[(Value::from_i48(1), Value::from_i48(2))],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("child table");
    let child_string = long_string(&mut pool, &mut alloc, &mut all_objects, b'c');

    {
        let mut context = GcContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let module = GcModule::new();
        context.roots.push(array_holder);
        context.roots.push(table_holder);
        context.roots.push(struct_holder);

        // Begin a cycle and propagate roots so the holders turn black.
        module
            .step(&mut context, &[Value::from_i48(0)])
            .expect("begin cycle");
        advance_to_atomic(&mut context, &module);

        // The fresh unrooted children are still white; mutate black holders now.
        array_set(array_holder, Value::from_i48(0), child_array, context.alloc)
            .expect("array write");
        let mut invoke = |_: Value, _: &[Value]| Ok(Value::NIL);
        table_set(
            table_holder,
            Value::from_i48(1),
            child_table,
            context.alloc,
            &mut invoke,
        )
        .expect("table write");
        // SAFETY: The struct owns one field and `child_string` is a live Value.
        unsafe {
            (*struct_instance.as_ptr()).fields_mut()[0] = child_string;
            gc_barrier_back_val(struct_holder.as_obj(), child_string);
        }

        // SAFETY: Each barrier must have reverted a black holder to gray.
        unsafe {
            assert_eq!((*array_holder.as_obj()).gc_color, GC_GRAY);
            assert_eq!((*table_holder.as_obj()).gc_color, GC_GRAY);
            assert_eq!(
                struct_holder.as_obj().cast::<GcHeader>().read().gc_color,
                GC_GRAY
            );
        }

        finish_cycle(&mut context, &module);

        // SAFETY: The children survived and remain reachable through holders.
        let remaining: Vec<*mut GcHeader> = unsafe {
            let mut pointers = Vec::new();
            let mut current = *context.all_objects;
            while !current.is_null() {
                pointers.push(current);
                current = (*current).next;
            }
            pointers
        };
        assert!(remaining.contains(&child_array.as_obj()));
        assert!(remaining.contains(&child_table.as_obj()));
        assert!(remaining.contains(&child_string.as_obj()));
        assert_eq!(
            array_get(array_holder, Value::from_i48(0)).expect("array read"),
            child_array
        );
        assert!(table_contains(table_holder, Value::from_i48(1)).expect("table contains"));
        // SAFETY: The struct field still references the surviving child string.
        unsafe {
            assert_eq!((*struct_instance.as_ptr()).fields_mut()[0], child_string);
        }

        context.roots.clear();
        module.collect(&mut context, &[]).expect("collect all");
        assert!((*context.all_objects).is_null());
    }

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}

pub fn forward_barriers_shade_children_on_upvalue_metatable_and_method_writes() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);

    let fiber_ptr = ObjFiber::new(&mut alloc, &mut all_objects, 0).expect("fiber");
    // SAFETY: `fiber_ptr` is a live ObjFiber with a 64-slot stack.
    let fiber = unsafe { &mut *fiber_ptr.as_ptr() };
    let upvalue_child = long_string(&mut pool, &mut alloc, &mut all_objects, b'u');
    let cell = fiber
        .capture_upvalue(4, &mut alloc, &mut all_objects, 0)
        .expect("upvalue");
    let metatable_child =
        table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("metatable");
    let holder =
        table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("holder metatable");
    let method_child = long_string(&mut pool, &mut alloc, &mut all_objects, b'm');
    let methods_table =
        table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("methods table");

    {
        let mut context = GcContext::new(&mut alloc, &mut all_objects, &mut pool, 0);

        // SAFETY: Force black parents and white children before each write.
        unsafe {
            (*cell).header.gc_color = GC_BLACK;
            (*upvalue_child.as_obj()).gc_color = GC_WHITE0;
        }
        // SAFETY: `cell` is a live upvalue.
        unsafe {
            context.barrier_forward_upvalue(cell, upvalue_child);
        }
        // SAFETY: The forward barrier shades the white child gray.
        unsafe {
            assert_eq!((*upvalue_child.as_obj()).gc_color, GC_GRAY);
        }

        // SAFETY: Force black holder and white metatable before the setter.
        unsafe {
            (*holder.as_obj()).gc_color = GC_BLACK;
            (*metatable_child.as_obj()).gc_color = GC_WHITE0;
        }
        table_set_metatable(holder, metatable_child).expect("set metatable");
        // SAFETY: The metatable write forward barrier shades the child gray.
        unsafe {
            assert_eq!((*metatable_child.as_obj()).gc_color, GC_GRAY);
            assert_eq!((*holder.as_obj()).gc_color, GC_BLACK);
        }

        // SAFETY: Force black methods table and white method value before a method write.
        unsafe {
            (*methods_table.as_obj()).gc_color = GC_BLACK;
            (*method_child.as_obj()).gc_color = GC_WHITE0;
        }
        // SAFETY: `methods_table` is a live table.
        unsafe {
            context.barrier_forward(methods_table.as_obj(), method_child);
        }
        // SAFETY: The forward barrier shades the white method gray.
        unsafe {
            assert_eq!((*method_child.as_obj()).gc_color, GC_GRAY);
            assert_eq!((*methods_table.as_obj()).gc_color, GC_BLACK);
        }
        // SAFETY: Restore colors so cleanup can collect normally.
        unsafe {
            (*cell).header.gc_color = 0;
            (*holder.as_obj()).gc_color = 0;
            (*metatable_child.as_obj()).gc_color = 0;
            (*methods_table.as_obj()).gc_color = 0;
            (*upvalue_child.as_obj()).gc_color = 0;
            (*method_child.as_obj()).gc_color = 0;
        }
        context.roots.push(holder);
        context.roots.push(methods_table);
        GcModule::new()
            .collect(&mut context, &[])
            .expect("collect forward barrier objects");
        context.roots.clear();
        GcModule::new()
            .collect(&mut context, &[])
            .expect("collect all forward objects");
        assert!((*context.all_objects).is_null());
    }

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
