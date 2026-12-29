use core::ptr::null_mut;

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::stdlib::{StringError, StringModule};
use elara::value::{GcHeader, InternPool, Value};

use super::support::{cleanup_objects, intern_value};

fn assert_error<T: core::fmt::Debug>(result: Result<T, StringError>, message: &str) {
    let error = result.expect_err("expected string error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

pub fn string_utf8_helpers_validate_and_count_scalar_values() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let valid_inputs: &[(&[u8], usize)] = &[
        (b"", 0),
        (b"hello", 5),
        (b"\xC3\xA9", 1),
        (b"\xE2\x82\xAC", 1),
        (b"\xE0\xA0\x80", 1),
        (b"\xEF\xBF\xBF", 1),
        (b"\xF0\x9F\x98\x80", 1),
        (b"\xF0\x90\x80\x80", 1),
        (b"\xF4\x8F\xBF\xBF", 1),
        (b"a\xC3\xA9\xE2\x82\xAC\xF0\x9F\x98\x80", 4),
        (b"\0", 1),
    ];
    let valid: Vec<_> = valid_inputs
        .iter()
        .map(|(bytes, count)| {
            (
                intern_value(&mut pool, &mut alloc, &mut all_objects, bytes),
                *count,
            )
        })
        .collect();
    let invalid_inputs: &[&[u8]] = &[
        b"\x80",
        b"\xBF",
        b"\xC0\x80",
        b"\xC1\xBF",
        b"\xE0\x80\x80",
        b"\xE0\x9F\xBF",
        b"\xF0\x80\x80\x80",
        b"\xF0\x8F\xBF\xBF",
        b"\xED\xA0\x80",
        b"\xED\xBF\xBF",
        b"\xF4\x90\x80\x80",
        b"\xF5\x80\x80\x80",
        b"\xC3",
        b"\xE2\x82",
        b"\xF0\x9F\x98",
        b"\xC3\x28",
        b"\xE2\x28\xA1",
        b"\xF0\x28\x8C\xBC",
        b"\xF8\x88\x80\x80\x80",
        b"\xFC\x84\x80\x80\x80\x80",
        b"\xFE",
        b"\xFF",
    ];
    let invalid: Vec<_> = invalid_inputs
        .iter()
        .map(|bytes| intern_value(&mut pool, &mut alloc, &mut all_objects, bytes))
        .collect();

    let module = StringModule::new();
    for (value, expected_len) in valid {
        assert_eq!(
            module.is_utf8(&[value]).expect("is_utf8 valid"),
            Value::TRUE
        );
        assert_eq!(
            module.utf8_len(&[value]).expect("utf8_len valid"),
            Value::from_i48(expected_len as i64)
        );
    }
    for value in invalid {
        assert_eq!(
            module.is_utf8(&[value]).expect("is_utf8 invalid"),
            Value::FALSE
        );
        assert_eq!(
            module.utf8_len(&[value]).expect("utf8_len invalid"),
            Value::NIL
        );
    }

    for function in ["is_utf8", "utf8_len"] {
        let result = if function == "is_utf8" {
            module.is_utf8(&[])
        } else {
            module.utf8_len(&[])
        };
        assert_error(result, &format!("string.{function} expects 1 argument"));
        let result = if function == "is_utf8" {
            module.is_utf8(&[Value::NIL])
        } else {
            module.utf8_len(&[Value::NIL])
        };
        assert_error(result, &format!("string.{function} expects a string"));
    }

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
