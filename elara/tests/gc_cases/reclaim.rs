use core::ptr::null_mut;

use elara::gc::GcAllocator;
use elara::stdlib::{GcContext, GcModule};
use elara::value::{
    GcHeader, InternPool, ObjArray, ObjEnum, ObjEnumType, ObjStruct, ObjStructType, ObjTable,
    ObjType, Value, VariantDesc,
};

use super::support::{array_from_values, cleanup_objects, long_string, table_from_entries};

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

    let bytes_before = alloc.bytes_allocated;

    {
        let mut context = GcContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let module = GcModule::new();
        context.roots.push(root);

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
        assert!(!remaining.contains(&dead_string.as_obj()));
        assert!(!remaining.contains(&cycle_array.as_obj()));
        assert!(!remaining.contains(&cycle_table.as_obj()));
        assert!(!remaining.contains(&dead_struct_value.as_obj()));
        assert!(!remaining.contains(&dead_enum_value.as_obj()));
        assert!(!remaining.contains(&struct_ty.as_ptr().cast::<GcHeader>()));
        assert!(!remaining.contains(&enum_ty.as_ptr().cast::<GcHeader>()));

        context.roots.clear();
        module.collect(&mut context, &[]).expect("collect all");
        assert_eq!(context.alloc.bytes_allocated, 0);
        assert!((*context.all_objects).is_null());
    }

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
