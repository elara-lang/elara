use core::ptr::null_mut;

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::stdlib::{StringContext, StringError, StringModule};
use elara::value::{GcHeader, InternPool, Value};

use super::support::{cleanup_objects, intern_value, string_bytes};

fn assert_error<T: core::fmt::Debug>(result: Result<T, StringError>, message: &str) {
    let error = result.expect_err("expected string error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

pub(super) fn check_string_transform() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let plain = intern_value(&mut pool, &mut alloc, &mut all_objects, b"abc");
    let empty = intern_value(&mut pool, &mut alloc, &mut all_objects, b"");
    let comma = intern_value(&mut pool, &mut alloc, &mut all_objects, b",");
    let ab = intern_value(&mut pool, &mut alloc, &mut all_objects, b"ab");
    let x = intern_value(&mut pool, &mut alloc, &mut all_objects, b"x");
    let dash = intern_value(&mut pool, &mut alloc, &mut all_objects, b"-");
    let hyphenated = intern_value(&mut pool, &mut alloc, &mut all_objects, b"a-b-c");
    let plus = intern_value(&mut pool, &mut alloc, &mut all_objects, b"+");
    let repeated_a = intern_value(&mut pool, &mut alloc, &mut all_objects, b"aaaa");
    let double_a = intern_value(&mut pool, &mut alloc, &mut all_objects, b"aa");
    let letter_b = intern_value(&mut pool, &mut alloc, &mut all_objects, b"b");
    let mixed_case = intern_value(&mut pool, &mut alloc, &mut all_objects, b"AbC123\xC3\xA9");
    let padded = intern_value(
        &mut pool,
        &mut alloc,
        &mut all_objects,
        b" \t\n hello \r\x0b\x0c ",
    );
    let spaced = intern_value(&mut pool, &mut alloc, &mut all_objects, b"  hi  ");
    let only_whitespace = intern_value(&mut pool, &mut alloc, &mut all_objects, b" \t\n\r\x0b\x0c");
    let hello_world = intern_value(&mut pool, &mut alloc, &mut all_objects, b"hello world");
    let hello = intern_value(&mut pool, &mut alloc, &mut all_objects, b"hello");
    let world = intern_value(&mut pool, &mut alloc, &mut all_objects, b"world");

    let mut context = StringContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let module = StringModule::new();

    for (args, expected) in [
        (vec![hyphenated, dash, plus], b"a+b+c".as_slice()),
        (vec![repeated_a, double_a, letter_b], b"bb"),
        (vec![plain, comma, dash], b"abc"),
        (vec![plain, empty, dash], b"abc"),
        (vec![empty, ab, x], b""),
        (vec![plain, ab, empty], b"c"),
    ] {
        let replaced = module.replace(&mut context, &args).expect("replace");
        assert_eq!(string_bytes(replaced), expected, "args={args:?}");
    }
    let unchanged = module
        .replace(&mut context, &[plain, empty, dash])
        .expect("empty target");
    assert_eq!(unchanged.as_obj(), plain.as_obj());
    assert_error(
        module.replace(&mut context, &[plain, dash]),
        "string.replace expects 3 arguments",
    );
    assert_error(
        module.replace(&mut context, &[plain, dash, plus, comma]),
        "string.replace expects 3 arguments",
    );
    assert_error(
        module.replace(&mut context, &[Value::NIL, dash, plus]),
        "string.replace expects a string",
    );
    assert_error(
        module.replace(&mut context, &[plain, Value::NIL, plus]),
        "string.replace expects a string",
    );
    assert_error(
        module.replace(&mut context, &[plain, dash, Value::NIL]),
        "string.replace expects a string",
    );

    for (function, kind, expected) in [
        ("upper", 0u8, b"ABC123\xC3\xA9".as_slice()),
        ("lower", 1u8, b"abc123\xC3\xA9"),
    ] {
        let result = match kind {
            0 => module.upper(&mut context, &[mixed_case]),
            _ => module.lower(&mut context, &[mixed_case]),
        }
        .expect("case mapping");
        assert_eq!(string_bytes(result), expected, "function={function}");
        let empty_result = match kind {
            0 => module.upper(&mut context, &[empty]),
            _ => module.lower(&mut context, &[empty]),
        }
        .expect("empty case mapping");
        assert_eq!(string_bytes(empty_result), b"");
        for args in [vec![], vec![plain, plain]] {
            let result = match kind {
                0 => module.upper(&mut context, &args),
                _ => module.lower(&mut context, &args),
            };
            assert_error(result, &format!("string.{function} expects 1 argument"));
        }
        let result = match kind {
            0 => module.upper(&mut context, &[Value::NIL]),
            _ => module.lower(&mut context, &[Value::NIL]),
        };
        assert_error(result, &format!("string.{function} expects a string"));
    }

    for (function, kind, expected) in [
        ("trim", 0u8, b"hello".as_slice()),
        ("trim_start", 1u8, b"hello \r\x0b\x0c "),
        ("trim_end", 2u8, b" \t\n hello"),
    ] {
        let result = match kind {
            0 => module.trim(&mut context, &[padded]),
            1 => module.trim_start(&mut context, &[padded]),
            _ => module.trim_end(&mut context, &[padded]),
        }
        .expect("trim");
        assert_eq!(string_bytes(result), expected, "function={function}");
        for args in [vec![], vec![padded, padded]] {
            let result = match kind {
                0 => module.trim(&mut context, &args),
                1 => module.trim_start(&mut context, &args),
                _ => module.trim_end(&mut context, &args),
            };
            assert_error(result, &format!("string.{function} expects 1 argument"));
        }
        let result = match kind {
            0 => module.trim(&mut context, &[Value::from_i48(1)]),
            1 => module.trim_start(&mut context, &[Value::from_i48(1)]),
            _ => module.trim_end(&mut context, &[Value::from_i48(1)]),
        };
        assert_error(result, &format!("string.{function} expects a string"));
    }
    assert_eq!(
        string_bytes(module.trim(&mut context, &[spaced]).expect("trim spaced")),
        b"hi"
    );
    assert_eq!(
        string_bytes(
            module
                .trim_start(&mut context, &[spaced])
                .expect("trim_start spaced")
        ),
        b"hi  "
    );
    assert_eq!(
        string_bytes(
            module
                .trim_end(&mut context, &[spaced])
                .expect("trim_end spaced")
        ),
        b"  hi"
    );
    assert_eq!(
        string_bytes(
            module
                .trim(&mut context, &[only_whitespace])
                .expect("trim whitespace")
        ),
        b""
    );

    for (function, kind) in [("starts_with", 0u8), ("ends_with", 1)] {
        let truthy = match kind {
            0 => module.starts_with(&[hello_world, hello]),
            _ => module.ends_with(&[hello_world, world]),
        }
        .expect("prefix suffix true");
        assert_eq!(truthy, Value::TRUE, "function={function}");
        let falsy = match kind {
            0 => module.starts_with(&[hello_world, world]),
            _ => module.ends_with(&[hello_world, hello]),
        }
        .expect("prefix suffix false");
        assert_eq!(falsy, Value::FALSE, "function={function}");
        let empty_match = match kind {
            0 => module.starts_with(&[hello_world, empty]),
            _ => module.ends_with(&[hello_world, empty]),
        }
        .expect("empty prefix suffix");
        assert_eq!(empty_match, Value::TRUE, "function={function}");
        let longer = match kind {
            0 => module.starts_with(&[hello, hello_world]),
            _ => module.ends_with(&[hello, hello_world]),
        }
        .expect("longer prefix suffix");
        assert_eq!(longer, Value::FALSE, "function={function}");
        for args in [vec![hello_world], vec![hello_world, hello, world]] {
            let result = match kind {
                0 => module.starts_with(&args),
                _ => module.ends_with(&args),
            };
            assert_error(result, &format!("string.{function} expects 2 arguments"));
        }
        for args in [vec![Value::NIL, hello], vec![hello_world, Value::NIL]] {
            let result = match kind {
                0 => module.starts_with(&args),
                _ => module.ends_with(&args),
            };
            assert_error(result, &format!("string.{function} expects a string"));
        }
    }

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
