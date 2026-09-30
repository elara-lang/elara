use core::ptr::{NonNull, null_mut};

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::stdlib::{MathContext, MathModule};
use elara::value::{GcHeader, InternPool, ObjBoxedI64, ObjType, Value};

use super::support::{cleanup_objects, intern_value};

fn assert_error<T: core::fmt::Debug>(result: Result<T, elara::stdlib::MathError>, message: &str) {
    let error = result.expect_err("expected math error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

pub fn math_rounding_and_idiv_follow_floor_trunc_half_away_and_overflow_rules() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let text = intern_value(&mut pool, &mut alloc, &mut all_objects, b"hello");

    let mut negative_large = ObjBoxedI64::new(-(1_i64 << 50), 0);
    let negative_large = Value::from_obj(
        NonNull::new(&raw mut negative_large.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    let mut min_int = ObjBoxedI64::new(i64::MIN, 0);
    let min_int = Value::from_obj(
        NonNull::new(&raw mut min_int.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    let mut max_int = ObjBoxedI64::new(i64::MAX, 0);
    let max_int = Value::from_obj(
        NonNull::new(&raw mut max_int.header).expect("non-null"),
        ObjType::BoxedI64,
    );

    let mut context = MathContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let module = MathModule::new();

    for (value, expected) in [
        (Value::from_i48(42), 42_i64),
        (Value::from_i48(-42), 42),
        (negative_large, 1_i64 << 50),
        (Value::from_i48(-140_737_488_355_328), 140_737_488_355_328),
    ] {
        let result = module.abs(&mut context, &[value]).expect("abs int");
        assert!(result.is_int());
        assert_eq!(result.to_i64(), Some(expected));
    }
    assert_error(module.abs(&mut context, &[min_int]), "Integer overflow");
    assert_error(
        module.abs(&mut context, &[Value::from_i48(-42), Value::from_i48(1)]),
        "math.abs expects 1 argument",
    );
    assert_error(
        module.abs(&mut context, &[Value::NIL]),
        "math.abs expects a number, got nil",
    );
    assert_error(
        module.abs(&mut context, &[text]),
        "math.abs expects a number, got string",
    );

    for value in [
        Value::from_f64(2.5),
        Value::from_f64(-2.5),
        Value::from_f64(f64::NAN),
        Value::from_f64(f64::NEG_INFINITY),
    ] {
        let result = module.abs(&mut context, &[value]).expect("abs float");
        assert!(result.is_float());
        let positive = if value.as_f64().is_nan() {
            result.as_f64().is_nan()
        } else {
            result.as_f64() == value.as_f64().abs()
        };
        assert!(positive);
    }

    let int_value = Value::from_i48(5);
    for (function, kind) in [("floor", 0u8), ("ceil", 1), ("trunc", 2), ("round", 3)] {
        let result = match kind {
            0 => module.floor(&mut context, &[int_value]),
            1 => module.ceil(&mut context, &[int_value]),
            2 => module.trunc(&mut context, &[int_value]),
            _ => module.round(&mut context, &[int_value]),
        }
        .expect("int rounding identity");
        assert_eq!(result, int_value, "function={function}");
    }
    for (function, kind) in [("floor", 0u8), ("ceil", 1), ("trunc", 2), ("round", 3)] {
        let result = match kind {
            0 => module.floor(&mut context, &[max_int]),
            1 => module.ceil(&mut context, &[max_int]),
            2 => module.trunc(&mut context, &[max_int]),
            _ => module.round(&mut context, &[max_int]),
        }
        .expect("boxed int rounding identity");
        assert_eq!(result.to_i64(), Some(i64::MAX), "function={function}");
    }

    for (function, kind, cases) in [
        (
            "floor",
            0u8,
            vec![(2.9, 2_i64), (-2.1, -3), (-0.0, 0), (5.0, 5)],
        ),
        (
            "ceil",
            1u8,
            vec![(2.1, 3_i64), (-2.9, -2), (-0.0, 0), (5.0, 5)],
        ),
        (
            "trunc",
            2u8,
            vec![(2.9, 2_i64), (-2.9, -2), (-0.0, 0), (5.0, 5)],
        ),
        (
            "round",
            3u8,
            vec![
                (2.5, 3_i64),
                (-2.5, -3),
                (2.4, 2),
                (-2.4, -2),
                (0.5, 1),
                (-0.5, -1),
            ],
        ),
    ] {
        for (input, expected) in cases {
            let args = [Value::from_f64(input)];
            let result = match kind {
                0 => module.floor(&mut context, &args),
                1 => module.ceil(&mut context, &args),
                2 => module.trunc(&mut context, &args),
                _ => module.round(&mut context, &args),
            }
            .expect("float rounding");
            assert_eq!(
                result.to_i64(),
                Some(expected),
                "function={function} input={input}"
            );
        }
        for bad in [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            9_223_372_036_854_775_808.0,
        ] {
            let args = [Value::from_f64(bad)];
            let result = match kind {
                0 => module.floor(&mut context, &args),
                1 => module.ceil(&mut context, &args),
                2 => module.trunc(&mut context, &args),
                _ => module.round(&mut context, &args),
            };
            assert_error(result, "Cannot convert float to int");
        }
        assert_error(
            match kind {
                0 => module.floor(&mut context, &[]),
                1 => module.ceil(&mut context, &[]),
                2 => module.trunc(&mut context, &[]),
                _ => module.round(&mut context, &[]),
            },
            &format!("math.{function} expects 1 argument"),
        );
        assert_error(
            match kind {
                0 => module.floor(&mut context, &[Value::NIL]),
                1 => module.ceil(&mut context, &[Value::NIL]),
                2 => module.trunc(&mut context, &[Value::NIL]),
                _ => module.round(&mut context, &[Value::NIL]),
            },
            &format!("math.{function} expects a number, got nil"),
        );
    }
    let min_float = module
        .floor(
            &mut context,
            &[Value::from_f64(-9_223_372_036_854_775_808.0)],
        )
        .expect("floor min boundary");
    assert_eq!(min_float.to_i64(), Some(i64::MIN));

    for (left, right, expected) in [
        (7_i64, 2_i64, 3_i64),
        (-7, 2, -4),
        (7, -2, -4),
        (-7, -2, 3),
        (7, -3, -3),
        (-7, -3, 2),
    ] {
        let result = module
            .idiv(
                &mut context,
                &[Value::from_i48(left), Value::from_i48(right)],
            )
            .expect("idiv");
        assert_eq!(result.to_i64(), Some(expected), "left={left} right={right}");
    }
    let max_result = module
        .idiv(&mut context, &[max_int, Value::from_i48(1)])
        .expect("idiv max");
    assert_eq!(max_result.to_i64(), Some(i64::MAX));
    let min_result = module
        .idiv(&mut context, &[min_int, Value::from_i48(1)])
        .expect("idiv min");
    assert_eq!(min_result.to_i64(), Some(i64::MIN));
    let result = module
        .idiv(&mut context, &[min_int, Value::from_i48(2)])
        .expect("idiv boxed");
    assert_eq!(result.to_i64(), Some(i64::MIN / 2));
    assert_error(
        module.idiv(&mut context, &[Value::from_i48(1), Value::from_i48(0)]),
        "Division by zero",
    );
    assert_error(
        module.idiv(&mut context, &[min_int, Value::from_i48(-1)]),
        "Integer overflow",
    );
    for args in [
        vec![Value::from_f64(1.0), Value::from_i48(2)],
        vec![Value::from_i48(1), Value::from_f64(2.0)],
        vec![Value::from_i48(1), Value::NIL],
        vec![Value::TRUE, Value::from_i48(1)],
    ] {
        assert_error(
            module.idiv(&mut context, &args),
            "math.idiv expects int arguments",
        );
    }
    for args in [
        vec![Value::from_i48(1)],
        vec![Value::from_i48(1), Value::from_i48(2), Value::from_i48(3)],
    ] {
        assert_error(
            module.idiv(&mut context, &args),
            "math.idiv expects 2 arguments",
        );
    }

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
