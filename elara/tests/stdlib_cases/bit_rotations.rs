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

pub fn bit_rotations_counts_and_swap_bytes_match_defined_semantics() {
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
    let mut bytes_header = ObjBoxedI64::new(0x0102_0304_0506_0708_i64, 0);
    let bytes = Value::from_obj(
        NonNull::new(&raw mut bytes_header.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    let mut context = BitContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let module = BitModule::new();
    let i = Value::from_i48;

    assert_eq!(module.rol(&mut context, &[i(1), i(1)]).expect("rol"), i(2));
    assert_eq!(
        module
            .rol(&mut context, &[i(1), i(64)])
            .expect("rol mask 0"),
        i(1)
    );
    assert_eq!(
        module
            .rol(&mut context, &[i(1), i(65)])
            .expect("rol mask 1"),
        i(2)
    );
    assert_eq!(
        module.rol(&mut context, &[min_int, i(1)]).expect("rol min"),
        i(1)
    );
    let rolled = module.rol(&mut context, &[i(1), i(63)]).expect("rol 63");
    assert_eq!(rolled.obj_type(), Some(ObjType::BoxedI64));
    assert_eq!(rolled.to_i64(), Some(i64::MIN));

    assert_eq!(
        module
            .ror(&mut context, &[i(1), i(64)])
            .expect("ror mask 0"),
        i(1)
    );
    let rotated = module.ror(&mut context, &[i(1), i(1)]).expect("ror 1");
    assert_eq!(rotated.obj_type(), Some(ObjType::BoxedI64));
    assert_eq!(rotated.to_i64(), Some(i64::MIN));
    let rotated_min = module.ror(&mut context, &[min_int, i(1)]).expect("ror min");
    assert_eq!(rotated_min.obj_type(), Some(ObjType::BoxedI64));
    assert_eq!(rotated_min.to_i64(), Some(0x4000_0000_0000_0000_i64));

    let pattern_value = 0x1234_5678_9ABC_DEF0_i64;
    let left = module
        .rol(&mut context, &[pattern, i(8)])
        .expect("rol pattern");
    let right = module
        .ror(&mut context, &[pattern, i(8)])
        .expect("ror pattern");
    let negative = module
        .rol(&mut context, &[pattern, i(-1)])
        .expect("rol negative");
    assert_eq!(
        left.to_i64(),
        Some((pattern_value as u64).rotate_left(8) as i64)
    );
    assert_eq!(
        right.to_i64(),
        Some((pattern_value as u64).rotate_right(8) as i64)
    );
    assert_eq!(
        negative.to_i64(),
        Some((pattern_value as u64).rotate_left(63) as i64)
    );
    assert_eq!(left.obj_type(), Some(ObjType::BoxedI64));
    assert_eq!(right.obj_type(), Some(ObjType::BoxedI64));
    assert_eq!(negative.obj_type(), Some(ObjType::BoxedI64));

    assert_eq!(
        module.swap_bytes(&mut context, &[i(0)]).expect("swap zero"),
        i(0)
    );
    assert_eq!(
        module
            .swap_bytes(&mut context, &[min_int])
            .expect("swap min"),
        i(128)
    );
    let swapped_one = module.swap_bytes(&mut context, &[i(1)]).expect("swap one");
    assert_eq!(swapped_one.obj_type(), Some(ObjType::BoxedI64));
    assert_eq!(swapped_one.to_i64(), Some(1_i64.swap_bytes()));
    let swapped = module
        .swap_bytes(&mut context, &[bytes])
        .expect("swap bytes");
    assert_eq!(swapped.obj_type(), Some(ObjType::BoxedI64));
    assert_eq!(
        swapped.to_i64(),
        Some(0x0102_0304_0506_0708_i64.swap_bytes())
    );

    assert_eq!(
        module
            .count_ones(&mut context, &[i(0)])
            .expect("count zero"),
        i(0)
    );
    assert_eq!(
        module
            .count_ones(&mut context, &[i(-1)])
            .expect("count minus one"),
        i(64)
    );
    assert_eq!(
        module
            .count_ones(&mut context, &[min_int])
            .expect("count min"),
        i(1)
    );
    assert_eq!(
        module
            .count_ones(&mut context, &[pattern])
            .expect("count pattern"),
        i(i64::from(pattern_value.count_ones()))
    );
    assert_eq!(
        module
            .leading_zeros(&mut context, &[i(0)])
            .expect("leading zero"),
        i(64)
    );
    assert_eq!(
        module
            .leading_zeros(&mut context, &[i(-1)])
            .expect("leading minus one"),
        i(0)
    );
    assert_eq!(
        module
            .leading_zeros(&mut context, &[i(1)])
            .expect("leading one"),
        i(63)
    );
    assert_eq!(
        module
            .leading_zeros(&mut context, &[min_int])
            .expect("leading min"),
        i(0)
    );
    assert_eq!(
        module
            .leading_zeros(&mut context, &[pattern])
            .expect("leading pattern"),
        i(i64::from(pattern_value.leading_zeros()))
    );
    assert_eq!(
        module
            .trailing_zeros(&mut context, &[i(0)])
            .expect("trailing zero"),
        i(64)
    );
    assert_eq!(
        module
            .trailing_zeros(&mut context, &[i(-1)])
            .expect("trailing minus one"),
        i(0)
    );
    assert_eq!(
        module
            .trailing_zeros(&mut context, &[i(8)])
            .expect("trailing eight"),
        i(3)
    );
    assert_eq!(
        module
            .trailing_zeros(&mut context, &[min_int])
            .expect("trailing min"),
        i(63)
    );
    assert_eq!(
        module
            .trailing_zeros(&mut context, &[pattern])
            .expect("trailing pattern"),
        i(i64::from(pattern_value.trailing_zeros()))
    );

    assert_error(
        module.rol(&mut context, &[i(1)]),
        "bit.rol expects 2 arguments",
    );
    assert_error(
        module.ror(&mut context, &[i(1), Value::from_f64(1.0)]),
        "bit.ror expects int arguments",
    );
    assert_error(
        module.swap_bytes(&mut context, &[]),
        "bit.swap_bytes expects 1 argument",
    );
    assert_error(
        module.swap_bytes(&mut context, &[Value::from_f64(1.0)]),
        "bit.swap_bytes expects int arguments",
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
