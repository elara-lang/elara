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

pub fn bit_functions_operate_on_full_64_bits_with_boxed_results() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let mut high_header = ObjBoxedI64::new(0xFFFF_0000_0000_0000_u64 as i64, 0);
    let high = Value::from_obj(
        NonNull::new(&raw mut high_header.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    let mut low_header = ObjBoxedI64::new(0x0F0F_FFFF_0000_0000, 0);
    let low = Value::from_obj(
        NonNull::new(&raw mut low_header.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    let mut min_header = ObjBoxedI64::new(i64::MIN, 0);
    let min_int = Value::from_obj(
        NonNull::new(&raw mut min_header.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    let mut mask_header = ObjBoxedI64::new(0x0000_FFFF_FFFF_FFFF, 0);
    let mask = Value::from_obj(
        NonNull::new(&raw mut mask_header.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    let mut max_header = ObjBoxedI64::new(i64::MAX, 0);
    let max_int = Value::from_obj(
        NonNull::new(&raw mut max_header.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    let mut xor_mask_header = ObjBoxedI64::new(0x00FF_0000_0000_0000, 0);
    let xor_mask = Value::from_obj(
        NonNull::new(&raw mut xor_mask_header.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    let mut pattern_header = ObjBoxedI64::new(0x0000_FFFF_0000_0000, 0);
    let pattern = Value::from_obj(
        NonNull::new(&raw mut pattern_header.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    let mut context = BitContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let module = BitModule::new();
    let i = Value::from_i48;

    assert_eq!(
        module
            .band(&mut context, &[i(0b1100), i(0b1010)])
            .expect("band small"),
        i(0b1000)
    );
    assert_eq!(
        module
            .bor(&mut context, &[i(0b1100), i(0b1010)])
            .expect("bor small"),
        i(0b1110)
    );
    assert_eq!(
        module
            .bxor(&mut context, &[i(0b1100), i(0b1010)])
            .expect("bxor small"),
        i(0b0110)
    );
    assert_eq!(
        module.bnot(&mut context, &[i(0)]).expect("bnot zero"),
        i(-1)
    );
    assert_eq!(
        module.bnot(&mut context, &[i(-1)]).expect("bnot minus one"),
        i(0)
    );

    let banded = module.band(&mut context, &[high, low]).expect("band full");
    assert!(banded.is_int());
    assert_eq!(banded.obj_type(), Some(ObjType::BoxedI64));
    assert_eq!(banded.to_i64(), Some(0x0F0F_0000_0000_0000_i64));

    let ored = module
        .bor(&mut context, &[min_int, mask])
        .expect("bor full");
    assert!(ored.is_int());
    assert_eq!(ored.obj_type(), Some(ObjType::BoxedI64));
    assert_eq!(ored.to_i64(), Some(0x8000_FFFF_FFFF_FFFF_u64 as i64));

    let xored = module
        .bxor(&mut context, &[max_int, xor_mask])
        .expect("bxor full");
    assert!(xored.is_int());
    assert_eq!(xored.obj_type(), Some(ObjType::BoxedI64));
    assert_eq!(xored.to_i64(), Some(i64::MAX ^ 0x00FF_0000_0000_0000));

    let inverted = module.bnot(&mut context, &[pattern]).expect("bnot full");
    assert!(inverted.is_int());
    assert_eq!(inverted.obj_type(), Some(ObjType::BoxedI64));
    assert_eq!(inverted.to_i64(), Some(!0x0000_FFFF_0000_0000_i64));

    let inverted_min = module.bnot(&mut context, &[min_int]).expect("bnot min");
    assert!(inverted_min.is_int());
    assert_eq!(inverted_min.obj_type(), Some(ObjType::BoxedI64));
    assert_eq!(inverted_min.to_i64(), Some(i64::MAX));

    assert_error(
        module.band(&mut context, &[Value::from_f64(1.0), i(1)]),
        "bit.band expects int arguments",
    );
    assert_error(
        module.bor(&mut context, &[i(1), Value::NIL]),
        "bit.bor expects int arguments",
    );
    assert_error(
        module.bxor(&mut context, &[i(1)]),
        "bit.bxor expects 2 arguments",
    );
    assert_error(
        module.bnot(&mut context, &[]),
        "bit.bnot expects 1 argument",
    );
    assert_error(
        module.bnot(&mut context, &[Value::from_f64(1.0)]),
        "bit.bnot expects int arguments",
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
