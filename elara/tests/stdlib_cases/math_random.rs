use core::ptr::{NonNull, null_mut};

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::stdlib::{MathContext, MathError, MathModule};
use elara::value::{GcHeader, InternPool, ObjBoxedI64, ObjType, Value};

use super::support::{cleanup_objects, intern_value};

fn assert_error<T: core::fmt::Debug>(result: Result<T, MathError>, message: &str) {
    let error = result.expect_err("expected math error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

pub fn math_random_is_deterministic_after_randomseed_and_respects_bounds() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let text = intern_value(&mut pool, &mut alloc, &mut all_objects, b"hello");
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

    let mut context = MathContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let mut module = MathModule::new();
    let mut other = MathModule::with_hash_seed(0);
    let first_a = module.random(&mut context, &[]).expect("random float");
    let first_b = other.random(&mut context, &[]).expect("other random float");
    assert_eq!(first_a.0, first_b.0);
    let hash_c = MathModule::with_hash_seed(17);
    let hash_d = MathModule::with_hash_seed(17);
    assert_eq!(
        hash_c.clone().random(&mut context, &[]).expect("hash c").0,
        hash_d.clone().random(&mut context, &[]).expect("hash d").0
    );

    assert_eq!(
        module
            .randomseed(&[Value::from_i48(12_345)])
            .expect("randomseed"),
        Value::NIL
    );
    other
        .randomseed(&[Value::from_i48(12_345)])
        .expect("other randomseed");
    let mut sequence_a = Vec::new();
    let mut sequence_b = Vec::new();
    for _ in 0..32 {
        sequence_a.push(module.random(&mut context, &[]).expect("random a").0);
        sequence_b.push(other.random(&mut context, &[]).expect("random b").0);
    }
    assert_eq!(sequence_a, sequence_b);
    module
        .randomseed(&[Value::from_i48(12_345)])
        .expect("reseed");
    assert_eq!(
        module
            .random(&mut context, &[])
            .expect("first after reseed")
            .0,
        sequence_a[0]
    );
    let mut boxed = ObjBoxedI64::new(1_i64 << 50, 0);
    let boxed = Value::from_obj(
        NonNull::new(&raw mut boxed.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    module.randomseed(&[boxed]).expect("boxed seed");
    assert!(
        module
            .random(&mut context, &[])
            .expect("random after boxed seed")
            .is_float()
    );

    for _ in 0..1000 {
        let value = module
            .random(&mut context, &[])
            .expect("random float bounds");
        assert!(value.is_float());
        let number = value.as_f64();
        assert!((0.0..1.0).contains(&number), "value={number}");
    }
    for _ in 0..200 {
        let value = module
            .random(&mut context, &[Value::from_i48(10)])
            .expect("random bound");
        assert!(value.is_int());
        let number = value.to_i64().expect("int value");
        assert!((0..10).contains(&number), "value={number}");
    }
    assert_eq!(
        module
            .random(&mut context, &[Value::from_i48(1)])
            .expect("random bound 1")
            .to_i64(),
        Some(0)
    );
    for _ in 0..20 {
        let value = module
            .random(&mut context, &[max_int])
            .expect("random max bound");
        let number = value.to_i64().expect("boxed or inline int");
        assert!((0..i64::MAX).contains(&number), "value={number}");
    }
    for _ in 0..100 {
        let value = module
            .random(&mut context, &[Value::from_i48(-5), Value::from_i48(5)])
            .expect("random range");
        let number = value.to_i64().expect("int range");
        assert!((-5..5).contains(&number), "value={number}");
    }
    for _ in 0..20 {
        let value = module
            .random(&mut context, &[min_int, max_int])
            .expect("random large range");
        let number = value.to_i64().expect("large range int");
        assert!((i64::MIN..i64::MAX).contains(&number), "value={number}");
    }

    assert_error(
        module.random(
            &mut context,
            &[Value::from_i48(1), Value::from_i48(2), Value::from_i48(3)],
        ),
        "math.random expects 0, 1 or 2 arguments",
    );
    for bound in [
        Value::from_i48(0),
        Value::from_i48(-1),
        Value::from_f64(2.0),
        Value::NIL,
    ] {
        assert_error(
            module.random(&mut context, &[bound]),
            "math.random expects a positive integer bound",
        );
    }
    for args in [
        vec![Value::from_i48(5), Value::from_i48(5)],
        vec![Value::from_i48(7), Value::from_i48(3)],
        vec![Value::from_f64(1.0), Value::from_i48(2)],
        vec![Value::from_i48(1), Value::NIL],
    ] {
        assert_error(
            module.random(&mut context, &args),
            "math.random requires lo < hi",
        );
    }

    for args in [vec![], vec![Value::from_i48(1), Value::from_i48(2)]] {
        assert_error(
            module.randomseed(&args),
            "math.randomseed expects 1 argument",
        );
    }
    for seed in [Value::from_f64(1.0), Value::NIL, text] {
        assert_error(module.randomseed(&[seed]), "math.randomseed expects an int");
    }

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
