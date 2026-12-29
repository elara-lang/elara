use core::mem::size_of;
use core::ptr::NonNull;

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{
    GcHeader, InternPool, MapEntry, ObjArray, ObjBoxedI64, ObjString, ObjTable, ObjTuple, ObjType,
    TableError, Value,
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

pub fn assert_table_error<T: core::fmt::Debug>(result: Result<T, TableError>, message: &str) {
    let error = result.expect_err("expected table error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

pub fn cleanup_objects(alloc: &mut GcAllocator, all_objects: *mut GcHeader, pool: &mut InternPool) {
    // SAFETY: Every node on `all_objects` was allocated by the test's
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
                ObjType::Array => {
                    let array = current.cast::<ObjArray>();
                    if !(*array).data.is_null() {
                        alloc.free_bytes(
                            (*array).data.cast::<u8>(),
                            (*array).capacity as usize * size_of::<Value>(),
                        );
                    }
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjArray>());
                }
                ObjType::BoxedI64 => {
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjBoxedI64>());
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
                ObjType::Tuple => {
                    let tuple = current.cast::<ObjTuple>();
                    alloc.free_bytes(
                        current.cast::<u8>(),
                        ObjTuple::alloc_size((*tuple).len as usize),
                    );
                }
                _ => {}
            }
            current = next;
        }
    }
    pool.clear_buckets(alloc);
    assert_eq!(alloc.bytes_allocated, 0);
}
