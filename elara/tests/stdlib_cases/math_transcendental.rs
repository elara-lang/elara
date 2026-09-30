use core::ptr::{NonNull, null_mut};

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::stdlib::math::{E, PI};
use elara::stdlib::{MathError, MathModule};
use elara::value::{GcHeader, InternPool, ObjBoxedI64, ObjType, Value};

use super::support::{cleanup_objects, intern_value};

fn assert_error(result: Result<Value, MathError>, message: &str) {
    let error = result.expect_err("expected math error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

fn assert_close(actual: Value, expected: f64) {
    assert!(actual.is_float());
    let difference = (actual.as_f64() - expected).abs();
    assert!(
        difference <= 1e-12 * expected.abs().max(1.0),
        "actual={} expected={expected}",
        actual.as_f64()
    );
}

fn unary_call(module: &MathModule, name: &str, value: Value) -> Result<Value, MathError> {
    match name {
        "sqrt" => module.sqrt(&[value]),
        "sin" => module.sin(&[value]),
        "cos" => module.cos(&[value]),
        "tan" => module.tan(&[value]),
        "asin" => module.asin(&[value]),
        "acos" => module.acos(&[value]),
        "atan" => module.atan(&[value]),
        "exp" => module.exp(&[value]),
        "log2" => module.log2(&[value]),
        "log10" => module.log10(&[value]),
        "log" => module.log(&[value]),
        _ => panic!("unknown unary function {name}"),
    }
}

pub fn math_transcendental_functions_follow_ieee_domain_results() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let text = intern_value(&mut pool, &mut alloc, &mut all_objects, b"hello");
    let mut boxed = ObjBoxedI64::new(1_i64 << 50, 0);
    let boxed = Value::from_obj(
        NonNull::new(&raw mut boxed.header).expect("non-null"),
        ObjType::BoxedI64,
    );

    let module = MathModule::new();
    assert_close(module.sqrt(&[Value::from_i48(9)]).expect("sqrt"), 3.0);
    assert_close(module.sqrt(&[Value::from_f64(0.0)]).expect("sqrt 0"), 0.0);
    assert!(
        module
            .sqrt(&[Value::from_f64(-4.0)])
            .expect("sqrt negative")
            .as_f64()
            .is_nan()
    );
    assert!(
        module
            .sqrt(&[Value::from_f64(f64::NAN)])
            .expect("sqrt nan")
            .as_f64()
            .is_nan()
    );
    assert_eq!(
        module
            .sqrt(&[Value::from_f64(f64::INFINITY)])
            .expect("sqrt inf"),
        Value::from_f64(f64::INFINITY)
    );
    assert_close(module.sqrt(&[boxed]).expect("sqrt boxed"), 33_554_432.0);

    assert_close(module.sin(&[Value::from_f64(0.0)]).expect("sin 0"), 0.0);
    assert_close(
        module.sin(&[Value::from_f64(PI / 2.0)]).expect("sin pi/2"),
        1.0,
    );
    assert!(
        module
            .sin(&[Value::from_f64(f64::INFINITY)])
            .expect("sin inf")
            .as_f64()
            .is_nan()
    );
    assert_close(module.cos(&[Value::from_f64(0.0)]).expect("cos 0"), 1.0);
    assert_close(module.cos(&[Value::from_f64(PI)]).expect("cos pi"), -1.0);
    assert_close(module.tan(&[Value::from_f64(0.0)]).expect("tan 0"), 0.0);
    assert!(
        module
            .tan(&[Value::from_f64(f64::INFINITY)])
            .expect("tan inf")
            .as_f64()
            .is_nan()
    );

    assert_close(
        module.asin(&[Value::from_f64(1.0)]).expect("asin 1"),
        PI / 2.0,
    );
    assert_close(module.acos(&[Value::from_f64(1.0)]).expect("acos 1"), 0.0);
    assert!(
        module
            .asin(&[Value::from_f64(2.0)])
            .expect("asin domain")
            .as_f64()
            .is_nan()
    );
    assert!(
        module
            .acos(&[Value::from_f64(-2.0)])
            .expect("acos domain")
            .as_f64()
            .is_nan()
    );
    assert_close(
        module.atan(&[Value::from_f64(1.0)]).expect("atan 1"),
        PI / 4.0,
    );
    assert_close(
        module
            .atan2(&[Value::from_i48(1), Value::from_i48(1)])
            .expect("atan2 1,1"),
        PI / 4.0,
    );
    assert_close(
        module
            .atan2(&[Value::from_f64(0.0), Value::from_f64(-1.0)])
            .expect("atan2 0,-1"),
        PI,
    );
    assert_close(
        module
            .atan2(&[Value::from_f64(1.0), Value::from_f64(0.0)])
            .expect("atan2 1,0"),
        PI / 2.0,
    );

    assert_close(module.exp(&[Value::from_i48(0)]).expect("exp 0"), 1.0);
    assert_close(module.exp(&[Value::from_i48(1)]).expect("exp 1"), E);
    assert_eq!(
        module
            .exp(&[Value::from_f64(1000.0)])
            .expect("exp overflow"),
        Value::from_f64(f64::INFINITY)
    );
    assert_close(
        module
            .exp(&[Value::from_f64(-1000.0)])
            .expect("exp underflow"),
        0.0,
    );

    assert_close(module.log(&[Value::from_i48(1)]).expect("log 1"), 0.0);
    assert_close(module.log(&[Value::from_f64(E)]).expect("log e"), 1.0);
    assert_eq!(
        module.log(&[Value::from_f64(0.0)]).expect("log zero"),
        Value::from_f64(f64::NEG_INFINITY)
    );
    assert!(
        module
            .log(&[Value::from_f64(-1.0)])
            .expect("log negative")
            .as_f64()
            .is_nan()
    );
    assert_close(
        module
            .log(&[Value::from_i48(8), Value::from_i48(2)])
            .expect("log base 2"),
        3.0,
    );
    assert_close(
        module
            .log(&[Value::from_i48(100), Value::from_i48(10)])
            .expect("log base 10"),
        2.0,
    );
    assert!(
        module
            .log(&[Value::from_i48(1), Value::from_i48(1)])
            .expect("log base 1 at 1")
            .as_f64()
            .is_nan()
    );
    assert_eq!(
        module
            .log(&[Value::from_i48(2), Value::from_i48(1)])
            .expect("log base 1 +"),
        Value::from_f64(f64::INFINITY)
    );
    assert_eq!(
        module
            .log(&[Value::from_f64(0.5), Value::from_i48(1)])
            .expect("log base 1 -"),
        Value::from_f64(f64::NEG_INFINITY)
    );
    assert_close(module.log2(&[Value::from_i48(8)]).expect("log2"), 3.0);
    assert_eq!(
        module.log2(&[Value::from_f64(0.0)]).expect("log2 zero"),
        Value::from_f64(f64::NEG_INFINITY)
    );
    assert_close(module.log10(&[Value::from_i48(1000)]).expect("log10"), 3.0);
    assert!(
        module
            .log10(&[Value::from_f64(-1.0)])
            .expect("log10 negative")
            .as_f64()
            .is_nan()
    );

    for name in [
        "sqrt", "sin", "cos", "tan", "asin", "acos", "atan", "exp", "log", "log2", "log10",
    ] {
        for (value, type_name) in [(Value::NIL, "nil"), (text, "string")] {
            assert_error(
                unary_call(&module, name, value),
                &format!("math.{name} expects a number, got {type_name}"),
            );
        }
        let arity_message = if name == "log" {
            "math.log expects 1 or 2 arguments".to_string()
        } else {
            format!("math.{name} expects 1 argument")
        };
        assert_error(
            match name {
                "sqrt" => module.sqrt(&[]),
                "sin" => module.sin(&[]),
                "cos" => module.cos(&[]),
                "tan" => module.tan(&[]),
                "asin" => module.asin(&[]),
                "acos" => module.acos(&[]),
                "atan" => module.atan(&[]),
                "exp" => module.exp(&[]),
                "log" => module.log(&[]),
                "log2" => module.log2(&[]),
                _ => module.log10(&[]),
            },
            &arity_message,
        );
    }
    assert_error(
        module.atan2(&[Value::NIL, Value::from_i48(1)]),
        "math.atan2 expects a number, got nil",
    );
    assert_error(
        module.atan2(&[Value::from_i48(1), text]),
        "math.atan2 expects a number, got string",
    );
    assert_error(
        module.log(&[Value::NIL]),
        "math.log expects a number, got nil",
    );
    assert_error(
        module.log(&[Value::from_i48(1), text]),
        "math.log expects a number, got string",
    );
    for args in [
        vec![],
        vec![Value::from_i48(1), Value::from_i48(2), Value::from_i48(3)],
    ] {
        assert_error(module.log(&args), "math.log expects 1 or 2 arguments");
    }
    for args in [
        vec![Value::from_i48(1)],
        vec![Value::from_i48(1), Value::from_i48(2), Value::from_i48(3)],
    ] {
        assert_error(module.atan2(&args), "math.atan2 expects 2 arguments");
    }

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
