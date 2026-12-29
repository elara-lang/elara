use core::ptr::{NonNull, null_mut};

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::stdlib::{StringContext, StringError, StringModule};
use elara::value::{GcHeader, InternPool, ObjArray, ObjBoxedI64, ObjType, Value};

use super::support::{cleanup_objects, intern_value, string_bytes};

fn assert_error<T: core::fmt::Debug>(result: Result<T, StringError>, message: &str) {
    let error = result.expect_err("expected string error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

fn array_strings(value: Value) -> Vec<Vec<u8>> {
    assert!(value.is_obj_type(ObjType::Array));
    // SAFETY: The value tag was verified as ObjType::Array and points to a
    // live ObjArray with initialized inline Value slots.
    let array = unsafe { &*value.as_obj().cast::<ObjArray>() };
    let values = if array.data.is_null() || array.len == 0 {
        Vec::new()
    } else {
        // SAFETY: `array.data` holds `array.len` initialized Value slots.
        unsafe { core::slice::from_raw_parts(array.data, array.len as usize) }.to_vec()
    };
    values.into_iter().map(string_bytes).collect()
}

pub fn string_replace_split_rep_trim_case_and_prefix_suffix_follow_defined_edges() {
    super::string_transform::check_string_transform();
    const BYTE_C3: [u8; 1] = [0xC3];
    const BYTE_A9: [u8; 1] = [0xA9];
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let trailing = intern_value(&mut pool, &mut alloc, &mut all_objects, b"a,b,");
    let leading = intern_value(&mut pool, &mut alloc, &mut all_objects, b",a");
    let double = intern_value(&mut pool, &mut alloc, &mut all_objects, b"a,,b");
    let plain = intern_value(&mut pool, &mut alloc, &mut all_objects, b"abc");
    let empty = intern_value(&mut pool, &mut alloc, &mut all_objects, b"");
    let comma = intern_value(&mut pool, &mut alloc, &mut all_objects, b",");
    let utf8 = intern_value(&mut pool, &mut alloc, &mut all_objects, "é".as_bytes());
    let ab = intern_value(&mut pool, &mut alloc, &mut all_objects, b"ab");
    let x = intern_value(&mut pool, &mut alloc, &mut all_objects, b"x");
    let dash = intern_value(&mut pool, &mut alloc, &mut all_objects, b"-");
    let dashes = intern_value(&mut pool, &mut alloc, &mut all_objects, b"--");
    let mut max_int = ObjBoxedI64::new(i64::MAX, 0);
    let max_int = Value::from_obj(
        NonNull::new(&raw mut max_int.header).expect("non-null"),
        ObjType::BoxedI64,
    );

    let mut context = StringContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let module = StringModule::new();

    for (args, expected) in [
        (vec![trailing, comma], vec![b"a".as_slice(), b"b", b""]),
        (vec![leading, comma], vec![b"".as_slice(), b"a"]),
        (vec![double, comma], vec![b"a".as_slice(), b"", b"b"]),
        (vec![plain, comma], vec![b"abc".as_slice()]),
        (vec![empty, comma], vec![b"".as_slice()]),
        (vec![plain, empty], vec![b"a".as_slice(), b"b", b"c"]),
        (vec![empty, empty], vec![b"".as_slice()]),
        (
            vec![utf8, empty],
            vec![BYTE_C3.as_slice(), BYTE_A9.as_slice()],
        ),
    ] {
        let result = module.split(&mut context, &args).expect("split");
        let actual = array_strings(result);
        let expected: Vec<Vec<u8>> = expected.into_iter().map(|bytes| bytes.to_vec()).collect();
        assert_eq!(actual, expected, "args={args:?}");
    }
    assert_error(
        module.split(&mut context, &[plain]),
        "string.split expects 2 arguments",
    );
    assert_error(
        module.split(&mut context, &[comma, comma, comma]),
        "string.split expects 2 arguments",
    );
    assert_error(
        module.split(&mut context, &[Value::from_i48(1), comma]),
        "string.split expects a string",
    );
    assert_error(
        module.split(&mut context, &[plain, Value::NIL]),
        "string.split expects a string",
    );

    for (args, expected) in [
        (vec![ab, Value::from_i48(3)], b"ababab".as_slice()),
        (vec![ab, Value::from_i48(3), dash], b"ab-ab-ab"),
        (vec![ab, Value::from_i48(1)], b"ab"),
        (vec![ab, Value::from_i48(0)], b""),
        (vec![ab, Value::from_i48(-2)], b""),
        (vec![empty, Value::from_i48(5)], b""),
        (vec![ab, Value::from_i48(2), empty], b"abab"),
        (vec![x, Value::from_i48(3), dashes], b"x--x--x"),
    ] {
        let result = module.rep(&mut context, &args).expect("rep");
        assert_eq!(string_bytes(result), expected, "args={args:?}");
    }
    let long = module
        .rep(&mut context, &[plain, Value::from_i48(30)])
        .expect("rep long");
    assert_eq!(string_bytes(long), b"abc".repeat(30));
    assert_error(
        module.rep(&mut context, &[ab]),
        "string.rep expects 2 or 3 arguments",
    );
    assert_error(
        module.rep(&mut context, &[ab, Value::from_i48(2), dash, dash]),
        "string.rep expects 2 or 3 arguments",
    );
    assert_error(
        module.rep(&mut context, &[Value::from_i48(1), Value::from_i48(2)]),
        "string.rep expects a string",
    );
    assert_error(
        module.rep(&mut context, &[ab, Value::from_i48(2), Value::NIL]),
        "string.rep expects a string",
    );
    assert_error(
        module.rep(&mut context, &[ab, Value::from_f64(2.0)]),
        "string.rep expects an int",
    );
    assert_error(
        module.rep(&mut context, &[ab, Value::NIL]),
        "string.rep expects an int",
    );
    let error = module
        .rep(&mut context, &[plain, max_int])
        .expect_err("rep overflow");
    assert_eq!(error.status, ElaraStatus::ErrOom);
    assert_eq!(error.message, "Out of memory");

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
