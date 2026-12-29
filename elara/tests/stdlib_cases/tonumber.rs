use core::ptr::{NonNull, null_mut};

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{
    GcHeader, InternPool, ObjArray, ObjBoxedI64, ObjType, Value, table_from_entries,
};
use elara::vm::{PreludeContext, PreludeRuntime, RaisedError};

use super::support::{cleanup_objects, intern_value};

fn assert_error(result: Result<Value, RaisedError>, message: &str) {
    let error = result.expect_err("expected tonumber error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

pub fn tonumber_parses_radices_and_returns_nil_on_invalid_input() {
    let compiled =
        crate::common::compile_source("let a = tonumber(\"42\")\nlet b = tonumber(\"ff\", 16)\n")
            .expect("tonumber prelude calls compile");
    assert_eq!(compiled.binding("a").expect("a").register, Some(1));
    assert_eq!(compiled.binding("b").expect("b").register, Some(2));

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let empty_array =
        ObjArray::from_values(&mut alloc, &mut all_objects, 0, &[]).expect("empty array");
    let empty_array = Value::from_obj(empty_array.cast::<GcHeader>(), ObjType::Array);
    let empty_table =
        table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("empty table");

    let int_inputs = [
        ("42", 42_i64),
        (" -17 ", -17),
        ("0xFF", 255),
        ("0b101", 5),
        ("0o10", 8),
        ("1_000", 1000),
        ("-9223372036854775808", i64::MIN),
    ];
    let int_cases: Vec<_> = int_inputs
        .iter()
        .map(|(text, expected)| {
            (
                intern_value(&mut pool, &mut alloc, &mut all_objects, text.as_bytes()),
                *expected,
            )
        })
        .collect();
    let float_inputs = [
        ("2.5", 2.5_f64),
        (" -3.25 ", -3.25),
        ("1e3", 1000.0),
        ("5.", 5.0),
        ("inf", f64::INFINITY),
        ("-INFINITY", f64::NEG_INFINITY),
    ];
    let float_cases: Vec<_> = float_inputs
        .iter()
        .map(|(text, expected)| {
            (
                intern_value(&mut pool, &mut alloc, &mut all_objects, text.as_bytes()),
                *expected,
            )
        })
        .collect();
    let nan_input = intern_value(&mut pool, &mut alloc, &mut all_objects, b"NaN");
    let invalid_inputs = ["", "abc", "1__0", "0x", "1.2.3", "1e"];
    let invalid_cases: Vec<_> = invalid_inputs
        .iter()
        .map(|text| intern_value(&mut pool, &mut alloc, &mut all_objects, text.as_bytes()))
        .collect();
    let radix_inputs = [
        ("ff", 16, 255_i64),
        ("FF", 16, 255),
        ("1010", 2, 10),
        ("777", 8, 511),
        ("z", 36, 35),
        ("Z", 36, 35),
        ("-10", 2, -2),
        (" 10 ", 10, 10),
        ("-9223372036854775808", 10, i64::MIN),
    ];
    let radix_cases: Vec<_> = radix_inputs
        .iter()
        .map(|(text, radix, expected)| {
            (
                intern_value(&mut pool, &mut alloc, &mut all_objects, text.as_bytes()),
                *radix,
                *expected,
            )
        })
        .collect();
    let radix_invalid_inputs = [("", 10), ("-", 10), ("2", 2), ("g", 16), ("1_0", 10)];
    let radix_invalid_cases: Vec<_> = radix_invalid_inputs
        .iter()
        .map(|(text, radix)| {
            (
                intern_value(&mut pool, &mut alloc, &mut all_objects, text.as_bytes()),
                *radix,
            )
        })
        .collect();

    let mut boxed_int = ObjBoxedI64::new(1_i64 << 50, 0);
    let boxed_int = Value::from_obj(
        NonNull::new(&raw mut boxed_int.header).expect("non-null"),
        ObjType::BoxedI64,
    );

    let mut context = PreludeContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let runtime = PreludeRuntime::new();

    for (string, expected) in int_cases {
        let parsed = runtime
            .tonumber(&mut context, &[string])
            .expect("tonumber int");
        assert!(parsed.is_int());
        assert_eq!(parsed.to_i64(), Some(expected));
    }
    for (string, expected) in float_cases {
        let parsed = runtime
            .tonumber(&mut context, &[string])
            .expect("tonumber float");
        assert!(parsed.is_float());
        assert_eq!(parsed.as_f64().to_bits(), expected.to_bits());
    }
    let parsed_nan = runtime
        .tonumber(&mut context, &[nan_input])
        .expect("tonumber nan");
    assert!(parsed_nan.as_f64().is_nan());
    for string in invalid_cases {
        assert_eq!(
            runtime
                .tonumber(&mut context, &[string])
                .expect("tonumber invalid string"),
            Value::NIL
        );
    }

    for (string, radix, expected) in radix_cases {
        let parsed = runtime
            .tonumber(&mut context, &[string, Value::from_i48(i64::from(radix))])
            .expect("tonumber radix");
        assert_eq!(parsed.to_i64(), Some(expected), "radix={radix}");
    }
    for (string, radix) in radix_invalid_cases {
        assert_eq!(
            runtime
                .tonumber(&mut context, &[string, Value::from_i48(i64::from(radix))])
                .expect("tonumber invalid radix string"),
            Value::NIL
        );
    }

    for value in [Value::from_i48(42), boxed_int, Value::from_f64(2.5)] {
        assert_eq!(
            runtime
                .tonumber(&mut context, &[value])
                .expect("number identity"),
            value
        );
    }
    for value in [Value::NIL, Value::TRUE, empty_array, empty_table] {
        assert_eq!(
            runtime
                .tonumber(&mut context, &[value])
                .expect("non-number input"),
            Value::NIL
        );
    }
    for value in [Value::from_i48(42), Value::from_f64(2.5), Value::NIL] {
        assert_eq!(
            runtime
                .tonumber(&mut context, &[value, Value::from_i48(10)])
                .expect("base with non-string"),
            Value::NIL
        );
    }

    for base in [Value::from_f64(16.0), Value::TRUE, Value::NIL, empty_array] {
        assert_error(
            runtime.tonumber(&mut context, &[nan_input, base]),
            "tonumber base must be an int",
        );
    }
    for base in [-1_i64, 0, 1, 37, 100] {
        assert_error(
            runtime.tonumber(&mut context, &[nan_input, Value::from_i48(base)]),
            "tonumber base must be between 2 and 36",
        );
    }
    for args in [vec![], vec![nan_input, Value::from_i48(10), Value::NIL]] {
        assert_error(
            runtime.tonumber(&mut context, &args),
            "tonumber expects 1 or 2 arguments",
        );
    }

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
