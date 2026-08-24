use core::mem::size_of;
use core::ptr::NonNull;

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{
    FieldDesc, GcHeader, InternPool, MapEntry, ObjArray, ObjBoxedI64, ObjEnum, ObjEnumType,
    ObjString, ObjStruct, ObjStructType, ObjTable, ObjTuple, ObjType, Value, VariantDesc,
    validate_table_key,
};

fn assert_invalid_key(value: Value, expected: &str) {
    let error = validate_table_key(value).unwrap_err();
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, expected);
}

#[test]
fn invalid_table_keys_reject_nil_nan_struct_enum_and_tuple() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = core::ptr::null_mut();
    let mut pool = InternPool::new(1);

    let point_name = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"Point")
        .expect("Point name");
    let shape_name = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"Shape")
        .expect("Shape name");
    let field_name = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"x")
        .expect("field name");
    let variant_name = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"Circle")
        .expect("variant name");
    let key_name = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"key")
        .expect("key name");

    let fields = [FieldDesc::new(field_name.as_ptr(), core::ptr::null_mut())];
    let struct_ty = ObjStructType::new(
        &mut alloc,
        &mut all_objects,
        0,
        point_name.as_ptr(),
        &fields,
    )
    .expect("struct type");
    let variants = [VariantDesc::new(
        variant_name.as_ptr(),
        core::ptr::null_mut(),
        0,
    )];
    let enum_ty = ObjEnumType::new(
        &mut alloc,
        &mut all_objects,
        0,
        shape_name.as_ptr(),
        &variants,
    )
    .expect("enum type");
    let struct_instance =
        ObjStruct::new(&mut alloc, &mut all_objects, 0, struct_ty).expect("struct");
    let enum_instance = ObjEnum::new(&mut alloc, &mut all_objects, 0, enum_ty, 0).expect("enum");
    let array = ObjArray::from_values(
        &mut alloc,
        &mut all_objects,
        0,
        &[Value::from_i48(10), Value::from_i48(20)],
    )
    .expect("array");
    let table = ObjTable::with_capacity(&mut alloc, &mut all_objects, 0, 4).expect("table");
    let tuple = ObjTuple::from_values(
        &mut alloc,
        &mut all_objects,
        0,
        &[Value::from_i48(1), Value::from_i48(2)],
    )
    .expect("tuple");

    // SAFETY: All aggregate objects are live and initialized by the
    // constructors above.
    unsafe {
        assert_eq!((*struct_ty.as_ptr()).field_count, 1);
        assert_eq!((*(*struct_ty.as_ptr()).fields).name, field_name.as_ptr());
        assert_eq!((*enum_ty.as_ptr()).variant_count, 1);
        assert_eq!((*struct_instance.as_ptr()).field_count(), 1);
        assert_eq!((*struct_instance.as_ptr()).fields(), &[Value::NIL]);
        assert_eq!((*enum_instance.as_ptr()).field_count(), 0);
        assert_eq!((*array.as_ptr()).len, 2);
        assert_eq!((*array.as_ptr()).capacity, 2);
        assert_eq!(*((*array.as_ptr()).data.add(1)), Value::from_i48(20));
        assert_eq!((*table.as_ptr()).count, 0);
        assert_eq!((*table.as_ptr()).mask, 3);
        assert_eq!((*table.as_ptr()).capacity(), 4);
        assert_eq!(
            (*tuple.as_ptr()).values(),
            &[Value::from_i48(1), Value::from_i48(2)]
        );
    }

    let mut closure_header = GcHeader::new(ObjType::Closure, 0);
    let mut fiber_header = GcHeader::new(ObjType::Fiber, 0);
    let mut userdata_header = GcHeader::new(ObjType::Userdata, 0);
    let mut boxed = ObjBoxedI64::new(1_i64 << 50, 0);
    let valid_keys = [
        Value::TRUE,
        Value::FALSE,
        Value::from_i48(-5),
        Value::from_f64(1.5),
        Value::from_obj(
            NonNull::new(&raw mut boxed.header).expect("non-null"),
            ObjType::BoxedI64,
        ),
        Value::from_obj(
            NonNull::new(point_name.as_ptr().cast::<GcHeader>()).expect("non-null"),
            ObjType::String,
        ),
        Value::from_obj(
            NonNull::new(key_name.as_ptr().cast::<GcHeader>()).expect("non-null"),
            ObjType::String,
        ),
        Value::from_obj(array.cast::<GcHeader>(), ObjType::Array),
        Value::from_obj(table.cast::<GcHeader>(), ObjType::Table),
        Value::from_obj(
            NonNull::new(&raw mut closure_header).expect("non-null"),
            ObjType::Closure,
        ),
        Value::from_obj(
            NonNull::new(&raw mut fiber_header).expect("non-null"),
            ObjType::Fiber,
        ),
        Value::from_obj(
            NonNull::new(&raw mut userdata_header).expect("non-null"),
            ObjType::Userdata,
        ),
    ];
    for key in valid_keys {
        assert!(validate_table_key(key).is_ok());
    }

    assert_invalid_key(Value::NIL, "Invalid table key: nil or NaN");
    assert_invalid_key(Value::from_f64(f64::NAN), "Invalid table key: nil or NaN");
    assert_invalid_key(
        Value::from_obj(struct_instance.cast::<GcHeader>(), ObjType::Struct),
        "Invalid table key: Point",
    );
    assert_invalid_key(
        Value::from_obj(enum_instance.cast::<GcHeader>(), ObjType::Enum),
        "Invalid table key: Shape",
    );
    assert_invalid_key(
        Value::from_obj(tuple.cast::<GcHeader>(), ObjType::Tuple),
        "Invalid table key: tuple",
    );

    // SAFETY: Every node on `all_objects` was allocated by the constructors
    // and interning pool above; buffers are freed before their headers.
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
                _ => {}
            }
            current = next;
        }
    }
    pool.clear_buckets(&mut alloc);
    assert_eq!(alloc.bytes_allocated, 0);
}
