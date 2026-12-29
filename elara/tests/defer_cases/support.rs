use core::mem::size_of;
use core::ptr::NonNull;

use elara::gc::GcAllocator;
use elara::value::{
    GcHeader, InternPool, MapEntry, ObjString, ObjTable, ObjType, Value, table_from_entries,
    table_set_metatable,
};

pub fn intern_value(
    pool: &mut InternPool,
    alloc: &mut GcAllocator,
    all_objects: &mut *mut GcHeader,
    bytes: &[u8],
) -> Value {
    let string = pool
        .new_string(alloc, all_objects, 0, bytes)
        .expect("interned string");
    Value::from_obj(string.cast::<GcHeader>(), ObjType::String)
}

pub fn function_value(header: &mut GcHeader) -> Value {
    Value::from_obj(
        NonNull::new(&raw mut *header).expect("non-null"),
        ObjType::Closure,
    )
}

pub fn close_table(
    key_close: Value,
    close_fn: Value,
    alloc: &mut GcAllocator,
    all_objects: &mut *mut GcHeader,
) -> Value {
    let meta = table_from_entries(&[(key_close, close_fn)], alloc, all_objects, 0)
        .expect("close metatable");
    let table = table_from_entries(&[], alloc, all_objects, 0).expect("close table");
    table_set_metatable(table, meta).expect("set close metatable");
    table
}

pub fn cleanup_objects(alloc: &mut GcAllocator, all_objects: *mut GcHeader, pool: &mut InternPool) {
    // SAFETY: Every object on `all_objects` was allocated by the test's
    // constructors and interning pool; buffers are freed before their headers.
    unsafe {
        let mut current = all_objects;
        while !current.is_null() {
            let next = (*current).next;
            match (*current).obj_type {
                ObjType::String => {
                    let string = current.cast::<ObjString>();
                    let bytes = ObjString::alloc_size((*string).byte_len as usize);
                    alloc.free_bytes(current.cast::<u8>(), bytes);
                }
                ObjType::Table => {
                    let table = current.cast::<ObjTable>();
                    if !(*table).entries.is_null() {
                        alloc.free_bytes(
                            (*table).entries.cast::<u8>(),
                            ((*table).mask as usize + 1) * size_of::<MapEntry>(),
                        );
                    }
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjTable>());
                }
                _ => {}
            }
            current = next;
        }
    }
    pool.clear_buckets(alloc);
    assert_eq!(alloc.bytes_allocated, 0);
}
