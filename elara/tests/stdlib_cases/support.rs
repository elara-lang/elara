use core::mem::size_of;

use elara::gc::GcAllocator;
use elara::value::{
    FieldDesc, GcHeader, InternPool, MapEntry, ObjArray, ObjBoxedI64, ObjEnum, ObjEnumType,
    ObjString, ObjStruct, ObjStructType, ObjTable, ObjTuple, ObjType, Value, VariantDesc,
};
use elara::vm::{CallFrame, ObjFiber};

pub(super) fn intern_value(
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

pub(super) fn string_bytes(value: Value) -> Vec<u8> {
    assert!(value.is_obj_type(ObjType::String), "expected string");
    // SAFETY: The value tag was verified as ObjType::String and points to a
    // live immutable ObjString.
    unsafe { (*value.as_obj().cast::<ObjString>()).as_bytes().to_vec() }
}

pub(super) fn cleanup_objects(
    alloc: &mut GcAllocator,
    all_objects: *mut GcHeader,
    pool: &mut InternPool,
) {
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
                ObjType::StructType => {
                    let ty = current.cast::<ObjStructType>();
                    if !(*ty).fields.is_null() {
                        alloc.free_bytes(
                            (*ty).fields.cast::<u8>(),
                            (*ty).field_count as usize * size_of::<FieldDesc>(),
                        );
                    }
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjStructType>());
                }
                ObjType::EnumType => {
                    let ty = current.cast::<ObjEnumType>();
                    if !(*ty).variants.is_null() {
                        alloc.free_bytes(
                            (*ty).variants.cast::<u8>(),
                            (*ty).variant_count as usize * size_of::<VariantDesc>(),
                        );
                    }
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjEnumType>());
                }
                ObjType::Struct => {
                    let instance = current.cast::<ObjStruct>();
                    let bytes = ObjStruct::alloc_size((*instance).field_count());
                    alloc.free_bytes(current.cast::<u8>(), bytes);
                }
                ObjType::Enum => {
                    let instance = current.cast::<ObjEnum>();
                    let bytes = ObjEnum::alloc_size((*instance).field_count());
                    alloc.free_bytes(current.cast::<u8>(), bytes);
                }
                ObjType::Tuple => {
                    let tuple = current.cast::<ObjTuple>();
                    let bytes = ObjTuple::alloc_size((*tuple).len as usize);
                    alloc.free_bytes(current.cast::<u8>(), bytes);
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
                _ => {}
            }
            current = next;
        }
    }
    pool.clear_buckets(alloc);
    assert_eq!(alloc.bytes_allocated, 0);
}
