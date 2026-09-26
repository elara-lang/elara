use core::ptr::{NonNull, null_mut};

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{
    GcHeader, InternPool, ObjArray, ObjBoxedI64, ObjType, Value, table_from_entries,
};
use elara::vm::{PreludeContext, PreludeRuntime, RaisedError};

use super::support::{cleanup_objects, intern_value};

fn assert_error(result: Result<Value, RaisedError>, message: &str) {
    let error = result.expect_err("expected conversion error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

pub fn int_and_float_conversions_are_strict_and_report_exact_messages() {
    let compiled = crate::common::compile_source(
        "let a = int(1.9)\nlet b = float(2)\nlet c = int(\"0x10\")\nlet d = float(\"inf\")\n",
    )
    .expect("int and float prelude calls compile");
    assert_eq!(compiled.binding("a").expect("a").register, Some(1));
    assert_eq!(compiled.binding("b").expect("b").register, Some(2));
    assert_eq!(compiled.binding("c").expect("c").register, Some(3));
    assert_eq!(compiled.binding("d").expect("d").register, Some(4));

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let empty_array =
        ObjArray::from_values(&mut alloc, &mut all_objects, 0, &[]).expect("empty array");
    let empty_array = Value::from_obj(empty_array.cast::<GcHeader>(), ObjType::Array);
    let empty_table =
        table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("empty table");

    let mut boxed_for_same = ObjBoxedI64::new(1_i64 << 50, 0);
    let boxed_for_same = Value::from_obj(
        NonNull::new(&raw mut boxed_for_same.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    let int_valid_inputs = [
        ("42", 42_i64),
        (" +42 ", 42),
        ("-17", -17),
        ("1_000", 1000),
        ("0xFF", 255),
        ("0X1_0", 16),
        ("0o755", 493),
        ("-0o10", -8),
        ("0b1010_0101", 165),
        ("0B11_11", 15),
        ("-0x10", -16),
        ("9223372036854775807", i64::MAX),
        ("-9223372036854775808", i64::MIN),
    ];
    let int_valid: Vec<_> = int_valid_inputs
        .iter()
        .map(|(text, expected)| {
            (
                intern_value(&mut pool, &mut alloc, &mut all_objects, text.as_bytes()),
                *expected,
            )
        })
        .collect();
    let int_invalid_texts = [
        "",
        "abc",
        "1.5",
        "1__0",
        "_1",
        "1_",
        "0x",
        "0xG",
        "9223372036854775808",
        "-9223372036854775809",
    ];
    let int_invalid: Vec<_> = int_invalid_texts
        .iter()
        .map(|text| {
            (
                intern_value(&mut pool, &mut alloc, &mut all_objects, text.as_bytes()),
                *text,
            )
        })
        .collect();
    let float_valid_inputs = [
        ("2.5", 2.5_f64),
        (" -3.25 ", -3.25),
        ("+1e3", 1000.0),
        ("1E-2", 0.01),
        ("42", 42.0),
        ("5.", 5.0),
        ("inf", f64::INFINITY),
        ("+INF", f64::INFINITY),
        ("-infinity", f64::NEG_INFINITY),
    ];
    let float_valid: Vec<_> = float_valid_inputs
        .iter()
        .map(|(text, expected)| {
            (
                intern_value(&mut pool, &mut alloc, &mut all_objects, text.as_bytes()),
                *expected,
            )
        })
        .collect();
    let float_nan: Vec<_> = ["nan", "-NaN", "NAN"]
        .iter()
        .map(|text| intern_value(&mut pool, &mut alloc, &mut all_objects, text.as_bytes()))
        .collect();
    let float_invalid_texts = ["", "abc", "1e", "1.2.3", "1_000", "0x10", ".5", "infinityx"];
    let float_invalid: Vec<_> = float_invalid_texts
        .iter()
        .map(|text| {
            (
                intern_value(&mut pool, &mut alloc, &mut all_objects, text.as_bytes()),
                *text,
            )
        })
        .collect();

    let mut context = PreludeContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let runtime = PreludeRuntime::new();

    assert_eq!(
        runtime
            .int(&mut context, &[Value::from_i48(42)])
            .expect("int identity"),
        Value::from_i48(42)
    );
    assert_eq!(
        runtime
            .int(&mut context, &[boxed_for_same])
            .expect("boxed int identity"),
        boxed_for_same
    );
    for (input, expected) in [
        (3.9, 3_i64),
        (-3.9, -3),
        (0.0, 0),
        (-0.0, 0),
        (9_007_199_254_740_992.0, 9_007_199_254_740_992),
    ] {
        let converted = runtime
            .int(&mut context, &[Value::from_f64(input)])
            .expect("float to int");
        assert!(converted.is_int());
        assert_eq!(converted.to_i64(), Some(expected), "input={input}");
    }
    let large = runtime
        .int(
            &mut context,
            &[Value::from_f64(9_223_372_036_854_774_784.0)],
        )
        .expect("large float to int");
    assert!(large.is_obj_type(ObjType::BoxedI64));
    let min = runtime
        .int(
            &mut context,
            &[Value::from_f64(-9_223_372_036_854_775_808.0)],
        )
        .expect("min float to int");
    assert_eq!(min.to_i64(), Some(i64::MIN));
    for bad in [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        9_223_372_036_854_775_808.0,
        -9_223_372_036_854_775_808.0 * 2.0,
    ] {
        assert_error(
            runtime.int(&mut context, &[Value::from_f64(bad)]),
            "Cannot convert float to int",
        );
    }

    for (string, expected) in int_valid {
        let converted = runtime.int(&mut context, &[string]).expect("string to int");
        assert_eq!(converted.to_i64(), Some(expected));
    }
    for (string, text) in int_invalid {
        assert_error(
            runtime.int(&mut context, &[string]),
            &format!("Cannot convert string to int: '{text}'"),
        );
    }
    for (value, expected_type) in [
        (Value::NIL, "nil"),
        (Value::TRUE, "bool"),
        (empty_array, "array"),
        (empty_table, "table"),
    ] {
        assert_error(
            runtime.int(&mut context, &[value]),
            &format!("Cannot convert {expected_type} to int"),
        );
    }
    assert_error(runtime.int(&mut context, &[]), "int expects 1 argument");

    assert_eq!(
        runtime.float(&[Value::from_i48(42)]).expect("int to float"),
        Value::from_f64(42.0)
    );
    let mut boxed = ObjBoxedI64::new(i64::MAX, 0);
    let boxed = Value::from_obj(
        NonNull::new(&raw mut boxed.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    let converted_boxed = runtime.float(&[boxed]).expect("boxed int to float");
    assert_eq!(converted_boxed.as_f64(), i64::MAX as f64);
    let float_nan_value = Value::from_f64(f64::NAN);
    let converted_nan = runtime.float(&[float_nan_value]).expect("float identity");
    assert!(converted_nan.as_f64().is_nan());
    for (string, expected) in float_valid {
        let converted = runtime.float(&[string]).expect("string to float");
        assert_eq!(converted.as_f64().to_bits(), expected.to_bits());
    }
    for string in float_nan {
        let converted = runtime.float(&[string]).expect("nan string to float");
        assert!(converted.as_f64().is_nan());
    }
    for (string, text) in float_invalid {
        assert_error(
            runtime.float(&[string]),
            &format!("Cannot convert string to float: '{text}'"),
        );
    }
    for (value, expected_type) in [
        (Value::NIL, "nil"),
        (empty_array, "array"),
        (empty_table, "table"),
    ] {
        assert_error(
            runtime.float(&[value]),
            &format!("Cannot convert {expected_type} to float"),
        );
    }
    assert_error(runtime.float(&[]), "float expects 1 argument");

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
