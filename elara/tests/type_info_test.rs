use core::mem::size_of;
use core::ptr::{NonNull, null_mut};

use elara::gc::GcAllocator;
use elara::types::{ObjTypeInfo, TypeRef, TypeTag, check_type};
use elara::value::{
    GcHeader, InternPool, ObjBoxedI64, ObjEnum, ObjEnumType, ObjString, ObjStruct, ObjStructType,
    ObjTuple, ObjType, Value,
};

#[test]
fn optional_and_tuple_types_accept_nil_and_matching_arities_only() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = core::ptr::null_mut();
    let mut pool = InternPool::new(1);
    let point_name = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"Point")
        .expect("Point name");
    let shape_name = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"Shape")
        .expect("Shape name");

    let mut point_type = ObjStructType {
        header: GcHeader::new(ObjType::StructType, 0),
        name: point_name.as_ptr(),
        fields: null_mut(),
        methods: null_mut(),
        field_count: 0,
        reserved: [0; 6],
    };
    let mut shape_type = ObjEnumType {
        header: GcHeader::new(ObjType::EnumType, 0),
        name: shape_name.as_ptr(),
        variants: null_mut(),
        methods: null_mut(),
        variant_count: 0,
        reserved: [0; 6],
    };
    let point_ref = TypeRef::struct_ref(&raw mut point_type);
    let shape_ref = TypeRef::enum_ref(&raw mut shape_type);
    let mut struct_instance = ObjStruct {
        header: GcHeader::new(ObjType::Struct, 0),
        ty: &raw mut point_type,
    };
    let mut enum_instance = ObjEnum {
        header: GcHeader::new(ObjType::Enum, 0),
        ty: &raw mut shape_type,
        variant: 0,
        reserved: 0,
    };
    let struct_value = Value::from_obj(
        NonNull::new(&raw mut struct_instance.header).expect("non-null"),
        ObjType::Struct,
    );
    let enum_value = Value::from_obj(
        NonNull::new(&raw mut enum_instance.header).expect("non-null"),
        ObjType::Enum,
    );

    let int_type = TypeRef::builtin(TypeTag::Int);
    let float_type = TypeRef::builtin(TypeTag::Float);
    let string_type = TypeRef::builtin(TypeTag::String);

    let any = TypeRef::any();
    assert!(!any.optional);
    assert!(check_type(Value::NIL, &any));
    assert!(check_type(Value::from_f64(1.5), &any));
    let any_optional = TypeRef::any().optional();
    assert!(!any_optional.optional);
    assert_eq!(any_optional.render(), "any");

    let int_optional = int_type.clone().optional();
    assert!(check_type(Value::NIL, &int_optional));
    assert!(check_type(Value::from_i48(7), &int_optional));
    assert!(!check_type(Value::from_f64(7.0), &int_optional));
    assert!(!check_type(Value::TRUE, &int_optional));
    assert_eq!(int_optional.clone().optional(), int_type.clone().optional());

    assert!(check_type(Value::NIL, &TypeRef::nil()));
    assert!(!check_type(Value::from_i48(0), &TypeRef::nil()));
    assert!(check_type(Value::TRUE, &TypeRef::builtin(TypeTag::Bool)));
    assert!(check_type(Value::from_i48(7), &int_type));
    assert!(!check_type(Value::from_f64(7.0), &int_type));
    assert!(check_type(Value::from_f64(7.0), &float_type));
    assert!(!check_type(Value::from_i48(7), &float_type));

    let mut boxed = ObjBoxedI64::new(1_i64 << 50, 0);
    let boxed_value = Value::from_obj(
        NonNull::new(&raw mut boxed.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    assert!(check_type(boxed_value, &int_type));

    let mut string_header = GcHeader::new(ObjType::String, 0);
    let mut array_header = GcHeader::new(ObjType::Array, 0);
    let mut table_header = GcHeader::new(ObjType::Table, 0);
    let mut closure_header = GcHeader::new(ObjType::Closure, 0);
    let mut native_header = GcHeader::new(ObjType::NativeFn, 0);
    let mut fiber_header = GcHeader::new(ObjType::Fiber, 0);
    let mut userdata_header = GcHeader::new(ObjType::Userdata, 0);
    let string_value = Value::from_obj(
        NonNull::new(&raw mut string_header).expect("non-null"),
        ObjType::String,
    );
    let array_value = Value::from_obj(
        NonNull::new(&raw mut array_header).expect("non-null"),
        ObjType::Array,
    );
    let table_value = Value::from_obj(
        NonNull::new(&raw mut table_header).expect("non-null"),
        ObjType::Table,
    );
    let closure_value = Value::from_obj(
        NonNull::new(&raw mut closure_header).expect("non-null"),
        ObjType::Closure,
    );
    let native_value = Value::from_obj(
        NonNull::new(&raw mut native_header).expect("non-null"),
        ObjType::NativeFn,
    );
    let fiber_value = Value::from_obj(
        NonNull::new(&raw mut fiber_header).expect("non-null"),
        ObjType::Fiber,
    );
    let userdata_value = Value::from_obj(
        NonNull::new(&raw mut userdata_header).expect("non-null"),
        ObjType::Userdata,
    );
    assert!(check_type(string_value, &string_type));
    assert!(check_type(array_value, &TypeRef::builtin(TypeTag::Array)));
    assert!(check_type(table_value, &TypeRef::builtin(TypeTag::Table)));
    let function_type = TypeRef::builtin(TypeTag::Function);
    assert!(check_type(closure_value, &function_type));
    assert!(check_type(native_value, &function_type));
    assert!(check_type(fiber_value, &TypeRef::builtin(TypeTag::Fiber)));
    assert!(check_type(
        userdata_value,
        &TypeRef::builtin(TypeTag::Userdata)
    ));

    let empty_tuple =
        ObjTuple::from_values(&mut alloc, &mut all_objects, 0, &[]).expect("empty tuple");
    let one_tuple = ObjTuple::from_values(&mut alloc, &mut all_objects, 0, &[Value::from_i48(1)])
        .expect("one tuple");
    let two_tuple = ObjTuple::from_values(
        &mut alloc,
        &mut all_objects,
        0,
        &[Value::from_i48(1), Value::from_f64(2.5)],
    )
    .expect("two tuple");
    let nil_element_tuple = ObjTuple::from_values(&mut alloc, &mut all_objects, 0, &[Value::NIL])
        .expect("nil element tuple");
    let empty_value = Value::from_obj(empty_tuple.cast::<GcHeader>(), ObjType::Tuple);
    let one_value = Value::from_obj(one_tuple.cast::<GcHeader>(), ObjType::Tuple);
    let two_value = Value::from_obj(two_tuple.cast::<GcHeader>(), ObjType::Tuple);
    let nil_element_value = Value::from_obj(nil_element_tuple.cast::<GcHeader>(), ObjType::Tuple);
    let nested_tuple = ObjTuple::from_values(
        &mut alloc,
        &mut all_objects,
        0,
        &[two_value, Value::from_i48(3)],
    )
    .expect("nested tuple");
    let nested_value = Value::from_obj(nested_tuple.cast::<GcHeader>(), ObjType::Tuple);

    let unit_tuple_type = TypeRef::tuple(Vec::new());
    assert!(check_type(empty_value, &unit_tuple_type));
    assert!(!check_type(one_value, &unit_tuple_type));
    assert!(!check_type(Value::NIL, &unit_tuple_type));

    let one_tuple_type = TypeRef::tuple(vec![int_type.clone()]);
    assert!(check_type(one_value, &one_tuple_type));
    assert!(!check_type(empty_value, &one_tuple_type));
    assert!(!check_type(two_value, &one_tuple_type));

    let pair_type = TypeRef::tuple(vec![int_type.clone(), float_type.clone()]);
    assert!(check_type(two_value, &pair_type));
    assert!(!check_type(one_value, &pair_type));
    assert!(!check_type(empty_value, &pair_type));
    let optional_pair = pair_type.clone().optional();
    assert!(check_type(Value::NIL, &optional_pair));
    assert!(check_type(two_value, &optional_pair));
    assert!(!check_type(empty_value, &optional_pair));

    let optional_element_type = TypeRef::tuple(vec![int_type.clone().optional()]);
    assert!(check_type(nil_element_value, &optional_element_type));
    assert!(check_type(one_value, &optional_element_type));
    assert!(!check_type(empty_value, &optional_element_type));

    let nested_type = TypeRef::tuple(vec![pair_type.clone(), int_type.clone()]);
    assert!(check_type(nested_value, &nested_type));
    assert!(!check_type(two_value, &nested_type));

    assert!(check_type(struct_value, &point_ref));
    assert!(!check_type(struct_value, &shape_ref));
    assert!(!check_type(Value::NIL, &point_ref));
    assert!(check_type(Value::NIL, &point_ref.clone().optional()));
    assert!(check_type(enum_value, &shape_ref));
    assert!(!check_type(enum_value, &point_ref));
    assert!(!check_type(Value::NIL, &shape_ref));
    assert!(check_type(Value::NIL, &shape_ref.clone().optional()));

    assert_eq!(int_type.render(), "int");
    assert_eq!(int_optional.render(), "int?");
    assert_eq!(unit_tuple_type.render(), "()");
    assert_eq!(one_tuple_type.render(), "(int,)");
    assert_eq!(pair_type.render(), "(int, float)");
    assert_eq!(optional_pair.render(), "(int, float)?");
    assert_eq!(nested_type.render(), "((int, float), int)");
    assert_eq!(point_ref.render(), "Point");
    assert_eq!(shape_ref.clone().optional().render(), "Shape?");

    let optional_pair_type = pair_type.clone().optional();
    let tuple_info =
        ObjTypeInfo::from_type_ref(&mut alloc, &mut all_objects, 0, &optional_pair_type)
            .expect("tuple type info");
    // SAFETY: Both descriptors were just allocated and remain live.
    unsafe {
        let tuple_info = tuple_info.as_ref();
        assert_eq!(tuple_info.tag, TypeTag::Tuple);
        assert_eq!(tuple_info.optional, 1);
        assert_eq!(tuple_info.to_type_ref(), optional_pair_type);
        assert_eq!(tuple_info.render(), "(int, float)?");
        assert!(tuple_info.matches(Value::NIL));
        assert!(tuple_info.matches(two_value));
        assert!(!tuple_info.matches(one_value));

        let struct_info = ObjTypeInfo::from_type_ref(&mut alloc, &mut all_objects, 0, &point_ref)
            .expect("struct type info")
            .as_ref();
        assert_eq!(struct_info.to_type_ref(), point_ref);
        assert_eq!(struct_info.render(), "Point");
        assert!(struct_info.matches(struct_value));
        assert!(!struct_info.matches(enum_value));
    }

    // SAFETY: Every node on `all_objects` was allocated through `alloc` by the
    // interning pool, tuple constructors, or ObjTypeInfo construction.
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
                ObjType::Tuple => {
                    let tuple = current.cast::<ObjTuple>();
                    let bytes = ObjTuple::alloc_size((*tuple).len as usize);
                    alloc.free_bytes(current.cast::<u8>(), bytes);
                }
                ObjType::TypeInfo => {
                    let info = current.cast::<ObjTypeInfo>();
                    if !(*info).tuple_elements.is_null() {
                        alloc.free_bytes(
                            (*info).tuple_elements.cast::<u8>(),
                            (*info).tuple_arity as usize * size_of::<*mut ObjTypeInfo>(),
                        );
                    }
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjTypeInfo>());
                }
                _ => {}
            }
            current = next;
        }
    }
    pool.clear_buckets(&mut alloc);
    assert_eq!(alloc.bytes_allocated, 0);
}
