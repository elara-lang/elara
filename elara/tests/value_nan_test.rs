use core::ffi::c_void;
use core::mem::size_of;
use core::ptr::NonNull;

use elara::value::{
    ELARA_INT48_MAX, ELARA_INT48_MIN, GcHeader, ObjBoxedI64, ObjType, Value, val_from_i64,
};

#[test]
fn nan_tagging_encodes_and_decodes_f64_i48_boxed_i64_bool_nil_and_aligned_objects() {
    assert_eq!(size_of::<Value>(), 8);
    assert_eq!(size_of::<GcHeader>(), 16);
    assert_eq!(size_of::<ObjBoxedI64>(), 24);

    assert!(Value::NIL.is_nil());
    assert!(Value::NIL.is_falsy());
    assert!(!Value::NIL.is_truthy());

    assert!(Value::FALSE.is_bool());
    assert!(!Value::FALSE.as_bool());
    assert!(Value::FALSE.is_falsy());
    assert!(Value::TRUE.is_bool());
    assert!(Value::TRUE.as_bool());
    assert!(Value::TRUE.is_truthy());
    assert!(Value::from_bool(true) == Value::TRUE);
    assert!(Value::from_bool(false) == Value::FALSE);

    let zero_i48 = Value::from_i48(0);
    let zero_f64 = Value::from_f64(0.0);
    assert!(zero_i48.is_truthy());
    assert!(zero_f64.is_truthy());

    for value in [0_i64, 1, -1, 42, -42, ELARA_INT48_MIN, ELARA_INT48_MAX] {
        assert!(Value::fits_i48(value));
        let tagged = Value::from_i48(value);
        assert!(tagged.is_i48());
        assert!(tagged.is_int());
        assert!(tagged.is_number());
        assert!(!tagged.is_float());
        assert_eq!(tagged.as_i48(), value);
        assert_eq!(tagged.to_i64(), Some(value));
    }
    assert!(!Value::fits_i48(ELARA_INT48_MAX + 1));
    assert!(!Value::fits_i48(ELARA_INT48_MIN - 1));

    let mut boxed_max = ObjBoxedI64::new(i64::MAX, 0);
    let mut boxed_min = ObjBoxedI64::new(i64::MIN, 0);
    let max_ptr = NonNull::new(&raw mut boxed_max.header).expect("non-null");
    let min_ptr = NonNull::new(&raw mut boxed_min.header).expect("non-null");
    let v_max = Value::from_obj(max_ptr, ObjType::BoxedI64);
    let v_min = Value::from_obj(min_ptr, ObjType::BoxedI64);

    assert!(!v_max.is_i48());
    assert!(v_max.is_int());
    assert!(v_max.is_number());
    assert!(v_max.is_obj_type(ObjType::BoxedI64));
    assert_eq!(v_max.to_i64(), Some(i64::MAX));
    assert_eq!(v_min.to_i64(), Some(i64::MIN));

    for value in [
        0.0_f64,
        -0.0,
        core::f64::consts::PI,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        let tagged = Value::from_f64(value);
        assert!(tagged.is_float());
        assert!(tagged.is_number());
        assert_eq!(tagged.as_f64().to_bits(), value.to_bits());
    }

    for nan in [
        f64::NAN,
        -f64::NAN,
        f64::from_bits(0x7FF0_0000_0000_0001),
        f64::from_bits(0xFFF8_0000_0000_0000),
    ] {
        let tagged = Value::from_f64(nan);
        assert!(tagged.is_float());
        assert!(tagged.as_f64().is_nan());
        assert_eq!(tagged.0, 0x7FF8_0000_0000_0000);
    }

    let raw_ptr = 0x1234_5678_9ABC_usize as *mut c_void;
    let lightud = Value::from_lightud(raw_ptr);
    assert!(lightud.is_lightud());
    assert_eq!(lightud.as_lightud(), raw_ptr);

    let all_types = [
        ObjType::String,
        ObjType::Array,
        ObjType::Table,
        ObjType::StructType,
        ObjType::EnumType,
        ObjType::Struct,
        ObjType::Enum,
        ObjType::Tuple,
        ObjType::Proto,
        ObjType::Closure,
        ObjType::Upvalue,
        ObjType::Fiber,
        ObjType::Userdata,
        ObjType::NativeFn,
        ObjType::BoxedI64,
        ObjType::TypeInfo,
    ];
    for obj_type in all_types {
        let mut header = GcHeader::new(obj_type, 0);
        let ptr = NonNull::new(&raw mut header).expect("non-null");
        let tagged = Value::from_obj(ptr, obj_type);
        assert!(tagged.is_obj());
        assert_eq!(tagged.obj_type(), Some(obj_type));
        assert!(tagged.is_obj_type(obj_type));
        assert_eq!(tagged.as_obj() as *const GcHeader, &raw const header);
    }

    assert_eq!(
        val_from_i64(42, || panic!("inline values must not allocate")),
        Some(Value::from_i48(42))
    );
    let mut boxed = ObjBoxedI64::new(i64::MAX, 0);
    let boxed_ptr = NonNull::new(&raw mut boxed.header).expect("non-null");
    let boxed_value = val_from_i64(i64::MAX, || Some(boxed_ptr)).expect("boxed value");
    assert!(boxed_value.is_obj_type(ObjType::BoxedI64));
    assert_eq!(boxed_value.to_i64(), Some(i64::MAX));
}
