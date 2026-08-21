use core::mem::size_of;
use core::ptr::{NonNull, null_mut};

use elara::value::{
    ELARA_INT48_MAX, GcHeader, ObjBoxedI64, ObjEnum, ObjEnumType, ObjString, ObjStruct,
    ObjStructType, ObjTuple, ObjType, STR_FLAG_INTERNED, Value, VariantDesc, hash_u64,
};

fn make_string(bytes: &[u8], interned: bool, seed: u32) -> (Vec<u64>, Value) {
    let total = ObjString::alloc_size(bytes.len());
    let mut storage = vec![0u64; total.div_ceil(8)];
    let ptr = storage.as_mut_ptr().cast::<ObjString>();
    let mut header = GcHeader::new(ObjType::String, 0);
    if interned {
        header.flags |= STR_FLAG_INTERNED;
    }
    // SAFETY: `storage` is 8-byte aligned and large enough for the head,
    // payload bytes, and trailing NUL.
    unsafe {
        ptr.write(ObjString {
            header,
            byte_len: bytes.len() as u32,
            reserved: seed,
        });
        let payload = (ptr as *mut u8).add(size_of::<ObjString>());
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), payload, bytes.len());
        *payload.add(bytes.len()) = 0;
    }
    let value = Value::from_obj(
        NonNull::new(ptr.cast::<GcHeader>()).expect("non-null"),
        ObjType::String,
    );
    (storage, value)
}

fn make_tuple(values: &[Value]) -> (Vec<u64>, Value) {
    let total = ObjTuple::alloc_size(values.len());
    let mut storage = vec![0u64; total.div_ceil(8)];
    let ptr = storage.as_mut_ptr().cast::<ObjTuple>();
    // SAFETY: `storage` is aligned and large enough for the head and inline
    // Value slots.
    unsafe {
        ptr.write(ObjTuple {
            header: GcHeader::new(ObjType::Tuple, 0),
            len: values.len() as u32,
            reserved: 0,
        });
        let payload = (ptr as *mut u8).add(size_of::<ObjTuple>()).cast::<Value>();
        core::ptr::copy_nonoverlapping(values.as_ptr(), payload, values.len());
    }
    let value = Value::from_obj(
        NonNull::new(ptr.cast::<GcHeader>()).expect("non-null"),
        ObjType::Tuple,
    );
    (storage, value)
}

fn make_struct(ty: *mut ObjStructType, fields: &[Value]) -> (Vec<u64>, Value) {
    let total = ObjStruct::alloc_size(fields.len());
    let mut storage = vec![0u64; total.div_ceil(8)];
    let ptr = storage.as_mut_ptr().cast::<ObjStruct>();
    // SAFETY: `storage` is aligned and large enough for the head and inline
    // field slots.
    unsafe {
        ptr.write(ObjStruct {
            header: GcHeader::new(ObjType::Struct, 0),
            ty,
        });
        let payload = (ptr as *mut u8).add(size_of::<ObjStruct>()).cast::<Value>();
        core::ptr::copy_nonoverlapping(fields.as_ptr(), payload, fields.len());
    }
    let value = Value::from_obj(
        NonNull::new(ptr.cast::<GcHeader>()).expect("non-null"),
        ObjType::Struct,
    );
    (storage, value)
}

fn make_enum(ty: *mut ObjEnumType, variant: u32, fields: &[Value]) -> (Vec<u64>, Value) {
    let total = ObjEnum::alloc_size(fields.len());
    let mut storage = vec![0u64; total.div_ceil(8)];
    let ptr = storage.as_mut_ptr().cast::<ObjEnum>();
    // SAFETY: `storage` is aligned and large enough for the head and inline
    // variant payload slots.
    unsafe {
        ptr.write(ObjEnum {
            header: GcHeader::new(ObjType::Enum, 0),
            ty,
            variant,
            reserved: 0,
        });
        let payload = (ptr as *mut u8).add(size_of::<ObjEnum>()).cast::<Value>();
        core::ptr::copy_nonoverlapping(fields.as_ptr(), payload, fields.len());
    }
    let value = Value::from_obj(
        NonNull::new(ptr.cast::<GcHeader>()).expect("non-null"),
        ObjType::Enum,
    );
    (storage, value)
}

#[test]
fn numeric_equality_and_splitmix64_hashing_unify_i48_boxed_i64_and_f64() {
    let i_42 = Value::from_i48(42);
    let f_42 = Value::from_f64(42.0);
    let f_42_5 = Value::from_f64(42.5);
    assert!(i_42.val_equal(f_42));
    assert!(f_42.val_equal(i_42));
    assert!(!i_42.val_equal(f_42_5));
    assert_eq!(i_42.val_hash(), f_42.val_hash());

    let pos_zero = Value::from_f64(0.0);
    let neg_zero = Value::from_f64(-0.0);
    let int_zero = Value::from_i48(0);
    assert!(pos_zero.val_equal(neg_zero));
    assert!(neg_zero.val_equal(int_zero));
    assert_eq!(pos_zero.val_hash(), neg_zero.val_hash());
    assert_eq!(pos_zero.val_hash(), int_zero.val_hash());

    let nan = Value::from_f64(f64::NAN);
    assert!(!nan.val_equal(nan));

    let big_value = ELARA_INT48_MAX + 999_999;
    let mut boxed_a = ObjBoxedI64::new(big_value, 0);
    let mut boxed_b = ObjBoxedI64::new(big_value, 0);
    let mut boxed_c = ObjBoxedI64::new(big_value + 1, 0);
    let v_a = Value::from_obj(
        NonNull::new(&raw mut boxed_a.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    let v_b = Value::from_obj(
        NonNull::new(&raw mut boxed_b.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    let v_c = Value::from_obj(
        NonNull::new(&raw mut boxed_c.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    assert_ne!(v_a.as_obj(), v_b.as_obj());
    assert!(v_a.val_equal(v_b));
    assert!(!v_a.val_equal(v_c));
    assert_eq!(v_a.val_hash(), v_b.val_hash());
    assert_eq!(v_a.val_hash(), hash_u64(big_value as u64));

    let mut boxed_max = ObjBoxedI64::new(i64::MAX, 0);
    let v_max = Value::from_obj(
        NonNull::new(&raw mut boxed_max.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    let rounded_max = Value::from_f64(i64::MAX as f64);
    assert!(!v_max.val_equal(rounded_max));

    assert!(Value::NIL.val_equal(Value::NIL));
    assert!(Value::TRUE.val_equal(Value::from_bool(true)));
    assert!(!Value::TRUE.val_equal(Value::FALSE));
    assert_ne!(hash_u64(0), 0);
}

#[test]
fn struct_enum_tuple_equality_is_structural_and_reference_types_are_identity() {
    let (_str_a_storage, str_a) = make_string(b"hello", false, 1);
    let (_str_b_storage, str_b) = make_string(b"hello", false, 1);
    let (_str_c_storage, str_c) = make_string(b"world", false, 1);
    assert!(str_a.val_equal(str_b));
    assert!(!str_a.val_equal(str_c));
    assert_eq!(str_a.val_hash(), str_b.val_hash());

    let (_interned_a_storage, interned_a) = make_string(b"short", true, 1);
    let (_interned_b_storage, interned_b) = make_string(b"short", true, 1);
    assert!(!interned_a.val_equal(interned_b));
    assert!(interned_a.val_equal(interned_a));

    let (_tuple_a_storage, tuple_a) = make_tuple(&[Value::from_i48(1), Value::from_i48(2)]);
    let (_tuple_b_storage, tuple_b) = make_tuple(&[Value::from_i48(1), Value::from_i48(2)]);
    let (_tuple_c_storage, tuple_c) = make_tuple(&[Value::from_i48(1), Value::from_i48(3)]);
    let (_tuple_d_storage, tuple_d) = make_tuple(&[Value::from_i48(1)]);
    assert!(tuple_a.val_equal(tuple_b));
    assert!(!tuple_a.val_equal(tuple_c));
    assert!(!tuple_a.val_equal(tuple_d));

    let mut struct_ty_a = ObjStructType {
        header: GcHeader::new(ObjType::StructType, 0),
        name: null_mut(),
        fields: null_mut(),
        methods: null_mut(),
        field_count: 2,
        reserved: [0; 6],
    };
    let mut struct_ty_b = ObjStructType {
        header: GcHeader::new(ObjType::StructType, 0),
        name: null_mut(),
        fields: null_mut(),
        methods: null_mut(),
        field_count: 2,
        reserved: [0; 6],
    };
    let struct_ty_a_ptr: *mut ObjStructType = &raw mut struct_ty_a;
    let struct_ty_b_ptr: *mut ObjStructType = &raw mut struct_ty_b;
    let (_struct_a_storage, struct_a) =
        make_struct(struct_ty_a_ptr, &[Value::from_i48(1), Value::from_f64(2.0)]);
    let (_struct_b_storage, struct_b) =
        make_struct(struct_ty_a_ptr, &[Value::from_i48(1), Value::from_i48(2)]);
    let (_struct_c_storage, struct_c) =
        make_struct(struct_ty_b_ptr, &[Value::from_i48(1), Value::from_i48(2)]);
    assert!(struct_a.val_equal(struct_b));
    assert!(!struct_a.val_equal(struct_c));

    let mut variants = [
        VariantDesc {
            name: null_mut(),
            fields: null_mut(),
            field_count: 2,
            reserved: [0; 6],
        },
        VariantDesc {
            name: null_mut(),
            fields: null_mut(),
            field_count: 0,
            reserved: [0; 6],
        },
    ];
    let mut enum_ty = ObjEnumType {
        header: GcHeader::new(ObjType::EnumType, 0),
        name: null_mut(),
        variants: variants.as_mut_ptr(),
        methods: null_mut(),
        variant_count: 2,
        reserved: [0; 6],
    };
    let enum_ty_ptr: *mut ObjEnumType = &raw mut enum_ty;
    let (_enum_a_storage, enum_a) =
        make_enum(enum_ty_ptr, 0, &[Value::from_i48(7), Value::from_i48(8)]);
    let (_enum_b_storage, enum_b) =
        make_enum(enum_ty_ptr, 0, &[Value::from_i48(7), Value::from_i48(8)]);
    let (_enum_c_storage, enum_c) =
        make_enum(enum_ty_ptr, 0, &[Value::from_i48(7), Value::from_i48(9)]);
    let (_enum_d_storage, enum_d) = make_enum(enum_ty_ptr, 1, &[]);
    assert!(enum_a.val_equal(enum_b));
    assert!(!enum_a.val_equal(enum_c));
    assert!(!enum_a.val_equal(enum_d));

    for obj_type in [
        ObjType::Array,
        ObjType::Table,
        ObjType::Closure,
        ObjType::Fiber,
        ObjType::Userdata,
        ObjType::NativeFn,
        ObjType::Proto,
        ObjType::Upvalue,
    ] {
        let mut header_a = GcHeader::new(obj_type, 0);
        let mut header_b = GcHeader::new(obj_type, 0);
        let ptr_a = NonNull::new(&raw mut header_a).expect("non-null");
        let ptr_b = NonNull::new(&raw mut header_b).expect("non-null");
        let value_a = Value::from_obj(ptr_a, obj_type);
        let value_a_again = Value::from_obj(ptr_a, obj_type);
        let value_b = Value::from_obj(ptr_b, obj_type);
        assert!(value_a.val_equal(value_a_again));
        assert!(!value_a.val_equal(value_b));
    }
}
