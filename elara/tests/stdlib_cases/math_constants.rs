use core::ptr::{NonNull, null_mut};

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::stdlib::math::{E, INF, MAX_I48, MAX_INT, MIN_I48, MIN_INT, NAN, PI, TAU};
use elara::stdlib::{MathContext, MathModule};
use elara::value::{
    GcHeader, InternPool, ObjArray, ObjBoxedI64, ObjType, Value, table_from_entries,
    table_get_named,
};

use super::support::{cleanup_objects, intern_value};

pub fn math_constants_match_defined_values_and_types() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let text_value = intern_value(&mut pool, &mut alloc, &mut all_objects, b"hello");
    let array = ObjArray::from_values(&mut alloc, &mut all_objects, 0, &[]).expect("empty array");
    let array_value = Value::from_obj(array.cast::<GcHeader>(), ObjType::Array);
    let table_value =
        table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("empty table");
    let mut boxed_for_predicate = ObjBoxedI64::new(1_i64 << 50, 0);
    let boxed_for_predicate = Value::from_obj(
        NonNull::new(&raw mut boxed_for_predicate.header).expect("non-null"),
        ObjType::BoxedI64,
    );

    let mut context = MathContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let module = MathModule::new();
    let constants = module.constants(&mut context).expect("math constants");

    assert_eq!(constants.pi.as_f64().to_bits(), PI.to_bits());
    assert_eq!(constants.e.as_f64().to_bits(), E.to_bits());
    assert_eq!(constants.tau.as_f64().to_bits(), TAU.to_bits());
    assert!(constants.inf.is_float());
    assert_eq!(constants.inf.as_f64(), INF);
    assert!(constants.nan.is_float());
    assert!(constants.nan.as_f64().is_nan());
    assert_eq!(constants.nan.0, 0x7FF8_0000_0000_0000);
    assert_eq!(NAN.to_bits(), f64::NAN.to_bits());

    for (value, expected) in [
        (constants.max_int, MAX_INT),
        (constants.min_int, MIN_INT),
        (constants.max_i48, MAX_I48),
        (constants.min_i48, MIN_I48),
    ] {
        assert!(value.is_int());
        assert_eq!(value.to_i64(), Some(expected));
    }
    assert!(constants.max_int.is_obj_type(ObjType::BoxedI64));
    assert!(constants.min_int.is_obj_type(ObjType::BoxedI64));
    assert!(constants.max_i48.is_i48());
    assert!(constants.min_i48.is_i48());
    assert_eq!(constants.max_i48.to_i64(), Some(MAX_I48));
    assert_eq!(constants.min_i48.to_i64(), Some(MIN_I48));

    let exports = module.exports(&mut context).expect("math exports table");
    assert!(exports.is_obj_type(ObjType::Table));
    for (name, expected) in [
        ("pi", constants.pi),
        ("e", constants.e),
        ("tau", constants.tau),
        ("inf", constants.inf),
        ("nan", constants.nan),
        ("max_int", constants.max_int),
        ("min_int", constants.min_int),
        ("max_i48", constants.max_i48),
        ("min_i48", constants.min_i48),
    ] {
        let found = table_get_named(exports, name)
            .expect("table lookup")
            .expect("missing math constant");
        let same = if expected.is_int() {
            found.to_i64() == expected.to_i64()
        } else {
            found.0 == expected.0
        };
        assert!(same, "name={name}");
    }

    for (value, is_nan, is_inf, is_finite) in [
        (Value::from_i48(42), false, false, true),
        (boxed_for_predicate, false, false, true),
        (Value::from_f64(1.5), false, false, true),
        (Value::from_f64(-0.0), false, false, true),
        (Value::from_f64(f64::NAN), true, false, false),
        (Value::from_f64(f64::INFINITY), false, true, false),
        (Value::from_f64(f64::NEG_INFINITY), false, true, false),
    ] {
        let expected_nan = Value::from_bool(is_nan);
        let expected_inf = Value::from_bool(is_inf);
        let expected_finite = Value::from_bool(is_finite);
        assert_eq!(module.is_nan(&[value]).expect("is_nan"), expected_nan);
        assert_eq!(module.is_inf(&[value]).expect("is_inf"), expected_inf);
        assert_eq!(
            module.is_finite(&[value]).expect("is_finite"),
            expected_finite
        );
    }

    for (value, type_name) in [
        (Value::NIL, "nil"),
        (Value::TRUE, "bool"),
        (text_value, "string"),
        (array_value, "array"),
        (table_value, "table"),
    ] {
        for (function, kind) in [("is_nan", 0u8), ("is_inf", 1), ("is_finite", 2)] {
            let result = match kind {
                0 => module.is_nan(&[value]),
                1 => module.is_inf(&[value]),
                _ => module.is_finite(&[value]),
            };
            let error = result.expect_err("non-number predicate argument");
            assert_eq!(error.status, ElaraStatus::ErrRuntime);
            assert_eq!(
                error.message,
                format!("math.{function} expects a number, got {type_name}")
            );
        }
    }
    for (function, kind) in [("is_nan", 0u8), ("is_inf", 1), ("is_finite", 2)] {
        for args in [vec![], vec![Value::from_i48(1), Value::from_i48(2)]] {
            let result = match kind {
                0 => module.is_nan(&args),
                1 => module.is_inf(&args),
                _ => module.is_finite(&args),
            };
            let error = result.expect_err("predicate arity");
            assert_eq!(error.status, ElaraStatus::ErrRuntime);
            assert_eq!(error.message, format!("math.{function} expects 1 argument"));
        }
    }

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
