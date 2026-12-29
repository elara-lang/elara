use core::mem::size_of;

use elara::gc::GcAllocator;
use elara::value::{
    GcHeader, InternPool, MapEntry, ObjArray, ObjBoxedI64, ObjString, ObjTable, ObjTuple, ObjType,
    ObjUserdata, Value,
};
use elara::vm::{CallFrame, ObjClosure, ObjFiber, ObjUpvalue};

pub(super) fn long_string(
    pool: &mut InternPool,
    alloc: &mut GcAllocator,
    all_objects: &mut *mut GcHeader,
    fill: u8,
) -> Value {
    let bytes = vec![fill; 80];
    let string = pool
        .new_string(alloc, all_objects, 0, &bytes)
        .expect("long string");
    Value::from_obj(string.cast::<GcHeader>(), ObjType::String)
}

pub(super) fn array_from_values(
    values: &[Value],
    alloc: &mut GcAllocator,
    all_objects: &mut *mut GcHeader,
) -> Value {
    let array = ObjArray::from_values(alloc, all_objects, 0, values).expect("array");
    Value::from_obj(array.cast::<GcHeader>(), ObjType::Array)
}

pub(super) fn table_from_entries(
    entries: &[(Value, Value)],
    alloc: &mut GcAllocator,
    all_objects: &mut *mut GcHeader,
) -> Value {
    elara::value::table_from_entries(entries, alloc, all_objects, 0).expect("table")
}

pub(super) fn cleanup_objects(
    alloc: &mut GcAllocator,
    all_objects: *mut GcHeader,
    pool: &mut InternPool,
) {
    // SAFETY: Every remaining object on `all_objects` was allocated by the
    // test's constructors and interning pool; buffers are freed before headers.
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
                ObjType::BoxedI64 => {
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjBoxedI64>());
                }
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
                ObjType::Userdata => {
                    let userdata = current.cast::<ObjUserdata>();
                    if !(*userdata).payload.is_null() && (*userdata).size > 0 {
                        alloc.free_bytes((*userdata).payload, (*userdata).size);
                    }
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjUserdata>());
                }
                _ => {}
            }
            current = next;
        }
    }
    pool.clear_buckets(alloc);
    assert_eq!(alloc.bytes_allocated, 0);
}
