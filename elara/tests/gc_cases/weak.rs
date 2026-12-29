use core::ptr::null_mut;

use elara::gc::GcAllocator;
use elara::stdlib::{GcContext, GcModule};
use elara::value::{
    GcHeader, InternPool, ObjTable, ObjType, Value, table_contains, table_entries,
    table_from_entries, table_set_metatable,
};

use super::support::{cleanup_objects, long_string};

fn mode_metatable(
    pool: &mut InternPool,
    alloc: &mut GcAllocator,
    all_objects: &mut *mut GcHeader,
    key_mode: Value,
    mode: &[u8],
) -> Value {
    let mode_string = pool
        .new_string(alloc, all_objects, 0, mode)
        .expect("mode string");
    let mode_value = Value::from_obj(mode_string.cast::<GcHeader>(), ObjType::String);
    table_from_entries(&[(key_mode, mode_value)], alloc, all_objects, 0).expect("mode table")
}

fn table_version(value: Value) -> u32 {
    // SAFETY: All callers pass a live weak table value.
    unsafe { (*value.as_obj().cast::<ObjTable>()).version }
}

pub fn weak_tables_evict_white_keys_and_values_during_atomic_phase() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let key_mode = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"__mode")
        .expect("__mode");
    let key_mode = Value::from_obj(key_mode.cast::<GcHeader>(), ObjType::String);

    let meta_k = mode_metatable(&mut pool, &mut alloc, &mut all_objects, key_mode, b"k");
    let meta_v = mode_metatable(&mut pool, &mut alloc, &mut all_objects, key_mode, b"v");
    let meta_kv = mode_metatable(&mut pool, &mut alloc, &mut all_objects, key_mode, b"kv");

    let dead_k_key = long_string(&mut pool, &mut alloc, &mut all_objects, b'a');
    let strong_value = long_string(&mut pool, &mut alloc, &mut all_objects, b'b');
    let live_key = long_string(&mut pool, &mut alloc, &mut all_objects, b'c');
    let live_k_value = long_string(&mut pool, &mut alloc, &mut all_objects, b'd');
    let weak_k = table_from_entries(
        &[(dead_k_key, strong_value), (live_key, live_k_value)],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("k table");
    table_set_metatable(weak_k, meta_k).expect("k metatable");
    let k_version = table_version(weak_k);

    let dead_v_value = long_string(&mut pool, &mut alloc, &mut all_objects, b'e');
    let strong_key = long_string(&mut pool, &mut alloc, &mut all_objects, b'f');
    let live_v_key = long_string(&mut pool, &mut alloc, &mut all_objects, b'g');
    let live_v_value = long_string(&mut pool, &mut alloc, &mut all_objects, b'h');
    let weak_v = table_from_entries(
        &[(strong_key, dead_v_value), (live_v_key, live_v_value)],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("v table");
    table_set_metatable(weak_v, meta_v).expect("v metatable");
    let v_version = table_version(weak_v);

    let dead_kv_key = long_string(&mut pool, &mut alloc, &mut all_objects, b'i');
    let dead_kv_value = long_string(&mut pool, &mut alloc, &mut all_objects, b'j');
    let root_key = long_string(&mut pool, &mut alloc, &mut all_objects, b'k');
    let dead_kv_value2 = long_string(&mut pool, &mut alloc, &mut all_objects, b'l');
    let dead_kv_key2 = long_string(&mut pool, &mut alloc, &mut all_objects, b'm');
    let root_value = long_string(&mut pool, &mut alloc, &mut all_objects, b'n');
    let root_key2 = long_string(&mut pool, &mut alloc, &mut all_objects, b'o');
    let root_value2 = long_string(&mut pool, &mut alloc, &mut all_objects, b'p');
    let weak_kv = table_from_entries(
        &[
            (dead_kv_key, dead_kv_value),
            (root_key, dead_kv_value2),
            (dead_kv_key2, root_value),
            (root_key2, root_value2),
        ],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("kv table");
    table_set_metatable(weak_kv, meta_kv).expect("kv metatable");
    let kv_version = table_version(weak_kv);

    {
        let mut context = GcContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let module = GcModule::new();
        context.roots.push(weak_k);
        context.roots.push(weak_v);
        context.roots.push(weak_kv);
        context.roots.push(live_key);
        context.roots.push(live_v_value);
        context.roots.push(root_key);
        context.roots.push(root_value);
        context.roots.push(root_key2);
        context.roots.push(root_value2);
        let initial_white = context.current_white;
        module
            .collect(&mut context, &[])
            .expect("collect weak tables");
        assert_ne!(context.current_white, initial_white);

        assert!(!table_contains(weak_k, dead_k_key).expect("k dead"));
        assert!(table_contains(weak_k, live_key).expect("k live"));
        assert!(table_version(weak_k) > k_version);
        assert!(!table_contains(weak_v, strong_key).expect("v dead"));
        assert!(table_contains(weak_v, live_v_key).expect("v live"));
        assert!(table_version(weak_v) > v_version);
        assert_eq!(table_entries(weak_kv).expect("kv entries").len(), 1);
        assert!(!table_contains(weak_kv, dead_kv_key).expect("kv dead"));
        assert!(!table_contains(weak_kv, root_key).expect("kv dead value"));
        assert!(!table_contains(weak_kv, dead_kv_key2).expect("kv dead key"));
        assert!(table_contains(weak_kv, root_key2).expect("kv live"));
        assert!(table_version(weak_kv) > kv_version);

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
        // k-mode values are strong; v-mode keys are strong.
        assert!(remaining.contains(&strong_value.as_obj()));
        assert!(remaining.contains(&strong_key.as_obj()));
        assert!(!remaining.contains(&dead_k_key.as_obj()));
        assert!(!remaining.contains(&dead_v_value.as_obj()));
        assert!(!remaining.contains(&dead_kv_key.as_obj()));
        assert!(!remaining.contains(&dead_kv_value.as_obj()));
        assert!(!remaining.contains(&dead_kv_value2.as_obj()));
        assert!(!remaining.contains(&dead_kv_key2.as_obj()));

        context.roots.clear();
        module.collect(&mut context, &[]).expect("collect all");
        assert!((*context.all_objects).is_null());
    }

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
