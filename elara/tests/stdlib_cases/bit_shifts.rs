use core::ptr::{NonNull, null_mut};

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::stdlib::{BitContext, BitError, BitModule};
use elara::value::{GcHeader, InternPool, ObjBoxedI64, ObjType, Value};

use super::support::cleanup_objects;

fn assert_error<T: core::fmt::Debug>(result: Result<T, BitError>, message: &str) {
    let error = result.expect_err("expected bit error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

pub fn bit_shifts_mask_counts_and_distinguish_arithmetic_from_logical_right_shift() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let mut min_header = ObjBoxedI64::new(i64::MIN, 0);
    let min_int = Value::from_obj(
        NonNull::new(&raw mut min_header.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    let mut pattern_header = ObjBoxedI64::new(0x1234_5678_9ABC_DEF0_i64, 0);
    let pattern = Value::from_obj(
        NonNull::new(&raw mut pattern_header.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    let mut context = BitContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let module = BitModule::new();
    let i = Value::from_i48;

    assert_eq!(module.shl(&mut context, &[i(1), i(4)]).expect("shl"), i(16));
    assert_eq!(
        module.shr(&mut context, &[i(-8), i(1)]).expect("shr"),
        i(-4)
    );
    assert_eq!(
        module.shr(&mut context, &[i(-1), i(63)]).expect("shr sign"),
        i(-1)
    );
    assert_eq!(
        module.shr(&mut context, &[i(8), i(1)]).expect("shr pos"),
        i(4)
    );
    assert_eq!(
        module.ushr(&mut context, &[i(-1), i(63)]).expect("ushr 63"),
        i(1)
    );
    assert_eq!(
        module
            .ushr(&mut context, &[i(-1), i(64)])
            .expect("ushr mask 0"),
        i(-1)
    );
    assert_eq!(
        module
            .ushr(&mut context, &[min_int, i(63)])
            .expect("ushr min"),
        i(1)
    );

    let shifted = module.shl(&mut context, &[i(1), i(63)]).expect("shl 63");
    assert!(shifted.is_int());
    assert_eq!(shifted.obj_type(), Some(ObjType::BoxedI64));
    assert_eq!(shifted.to_i64(), Some(i64::MIN));

    let masked = module
        .shl(&mut context, &[i(1), i(-1)])
        .expect("shl negative count");
    assert_eq!(masked.obj_type(), Some(ObjType::BoxedI64));
    assert_eq!(masked.to_i64(), Some(i64::MIN));

    assert_eq!(
        module
            .shl(&mut context, &[i(1), i(64)])
            .expect("shl mask 0"),
        i(1)
    );
    assert_eq!(
        module
            .shl(&mut context, &[i(1), i(65)])
            .expect("shl mask 1"),
        i(2)
    );
    assert_eq!(
        module
            .shr(&mut context, &[i(-8), i(64)])
            .expect("shr mask 0"),
        i(-8)
    );
    assert_eq!(
        module
            .shr(&mut context, &[i(-8), i(65)])
            .expect("shr mask 1"),
        i(-4)
    );

    let logical = module.ushr(&mut context, &[i(-1), i(1)]).expect("ushr -1");
    assert_eq!(logical.obj_type(), Some(ObjType::BoxedI64));
    assert_eq!(logical.to_i64(), Some(i64::MAX));

    let logical_min = module
        .ushr(&mut context, &[min_int, i(1)])
        .expect("ushr min 1");
    let arithmetic_min = module
        .shr(&mut context, &[min_int, i(1)])
        .expect("shr min 1");
    assert_eq!(logical_min.obj_type(), Some(ObjType::BoxedI64));
    assert_eq!(arithmetic_min.obj_type(), Some(ObjType::BoxedI64));
    assert_eq!(logical_min.to_i64(), Some((i64::MIN as u64 >> 1) as i64));
    assert_eq!(arithmetic_min.to_i64(), Some(i64::MIN >> 1));
    assert_ne!(logical_min.to_i64(), arithmetic_min.to_i64());

    let shifted_pattern = module
        .ushr(&mut context, &[pattern, i(8)])
        .expect("ushr pattern");
    assert_eq!(shifted_pattern.obj_type(), Some(ObjType::BoxedI64));
    assert_eq!(
        shifted_pattern.to_i64(),
        Some((0x1234_5678_9ABC_DEF0_u64 >> 8) as i64)
    );

    assert_error(
        module.shl(&mut context, &[i(1)]),
        "bit.shl expects 2 arguments",
    );
    assert_error(
        module.shr(&mut context, &[Value::from_f64(1.0), i(1)]),
        "bit.shr expects int arguments",
    );
    assert_error(
        module.ushr(&mut context, &[i(1), Value::NIL]),
        "bit.ushr expects int arguments",
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
