use core::ptr::{NonNull, null_mut};

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::stdlib::{MathError, MathModule};
use elara::value::{GcHeader, InternPool, ObjBoxedI64, ObjType, Value};

use super::support::{cleanup_objects, intern_value};

fn assert_error<T: core::fmt::Debug>(result: Result<T, MathError>, message: &str) {
    let error = result.expect_err("expected math error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

pub fn math_min_max_clamp_preserve_selected_type_and_handle_nan() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let text = intern_value(&mut pool, &mut alloc, &mut all_objects, b"hello");
    let mut exact_large = ObjBoxedI64::new(9_007_199_254_740_993, 0);
    let exact_large = Value::from_obj(
        NonNull::new(&raw mut exact_large.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    let mut max_int = ObjBoxedI64::new(i64::MAX, 0);
    let max_int = Value::from_obj(
        NonNull::new(&raw mut max_int.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    let mut min_int = ObjBoxedI64::new(i64::MIN, 0);
    let min_int = Value::from_obj(
        NonNull::new(&raw mut min_int.header).expect("non-null"),
        ObjType::BoxedI64,
    );

    let module = MathModule::new();
    let one = Value::from_i48(1);
    let two = Value::from_i48(2);
    let three = Value::from_i48(3);
    assert_eq!(module.min(&[three, one, two]).expect("min ints"), one);
    assert_eq!(module.max(&[one, three, two]).expect("max ints"), three);
    assert_eq!(
        module.min(&[two, Value::from_f64(1.5)]).expect("min mixed"),
        Value::from_f64(1.5)
    );
    assert_eq!(
        module
            .max(&[Value::from_f64(2.0), three])
            .expect("max mixed keeps int"),
        three
    );
    assert_eq!(
        module
            .min(&[max_int, Value::from_i48(0)])
            .expect("min boxed"),
        Value::from_i48(0)
    );
    assert_eq!(
        module
            .max(&[min_int, Value::from_f64(-1.0)])
            .expect("max boxed"),
        Value::from_f64(-1.0)
    );
    let exact_float = Value::from_f64(9_007_199_254_740_992.0);
    assert_eq!(
        module.max(&[exact_large, exact_float]).expect("exact max"),
        exact_large
    );
    assert_eq!(
        module.min(&[exact_large, exact_float]).expect("exact min"),
        exact_float
    );

    for select in [
        module.min(&[one, Value::from_f64(f64::NAN), two]),
        module.max(&[one, Value::from_f64(f64::NAN), two]),
    ] {
        let result = select.expect("nan selection");
        assert!(result.is_float());
        assert!(result.as_f64().is_nan());
        assert_eq!(result.0, 0x7FF8_0000_0000_0000);
    }

    assert_eq!(
        module
            .clamp(&[Value::from_i48(5), Value::from_i48(0), Value::from_i48(10)])
            .expect("clamp middle"),
        Value::from_i48(5)
    );
    assert_eq!(
        module
            .clamp(&[Value::from_i48(-1), Value::from_i48(0), Value::from_i48(10)])
            .expect("clamp low"),
        Value::from_i48(0)
    );
    assert_eq!(
        module
            .clamp(&[Value::from_i48(11), Value::from_i48(0), Value::from_i48(10)])
            .expect("clamp high"),
        Value::from_i48(10)
    );
    assert_eq!(
        module
            .clamp(&[
                Value::from_f64(5.0),
                Value::from_i48(0),
                Value::from_i48(10)
            ])
            .expect("clamp float identity"),
        Value::from_f64(5.0)
    );
    assert_eq!(
        module
            .clamp(&[
                Value::from_i48(2),
                Value::from_f64(1.5),
                Value::from_f64(3.0)
            ])
            .expect("clamp mixed middle"),
        Value::from_i48(2)
    );
    assert_eq!(
        module
            .clamp(&[
                Value::from_f64(0.5),
                Value::from_f64(1.0),
                Value::from_i48(3)
            ])
            .expect("clamp mixed lo"),
        Value::from_f64(1.0)
    );
    assert_eq!(
        module
            .clamp(&[Value::from_i48(4), Value::from_i48(1), Value::from_f64(3.0)])
            .expect("clamp mixed hi"),
        Value::from_f64(3.0)
    );
    assert_eq!(
        module
            .clamp(&[exact_large, exact_float, max_int])
            .expect("clamp exact"),
        exact_large
    );
    let nan = Value::from_f64(f64::NAN);
    let clamped_nan = module
        .clamp(&[nan, Value::from_i48(0), Value::from_i48(1)])
        .expect("clamp nan");
    assert!(clamped_nan.is_float() && clamped_nan.as_f64().is_nan());
    assert_eq!(clamped_nan.0, nan.0);

    assert_error(module.min(&[]), "math.min expects at least 1 argument");
    assert_error(module.max(&[]), "math.max expects at least 1 argument");
    assert_error(
        module.min(&[one, Value::NIL]),
        "math.min expects a number, got nil",
    );
    assert_error(module.max(&[text]), "math.max expects a number, got string");
    assert_error(module.clamp(&[one, two]), "math.clamp expects 3 arguments");
    assert_error(
        module.clamp(&[one, text, three]),
        "math.clamp expects a number, got string",
    );
    assert_error(
        module.clamp(&[one, three, two]),
        "math.clamp requires lo <= hi",
    );
    assert_error(
        module.clamp(&[one, nan, two]),
        "math.clamp requires lo <= hi",
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
