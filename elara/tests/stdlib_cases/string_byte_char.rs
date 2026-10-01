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

pub fn string_slice_find_byte_char_handle_negative_indexes_and_bounds() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let abc = intern_value(&mut pool, &mut alloc, &mut all_objects, b"abc");
    let empty = intern_value(&mut pool, &mut alloc, &mut all_objects, b"");

    let mut context = StringContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let module = StringModule::new();

    assert_eq!(
        module.byte(&[abc]).expect("byte default"),
        Value::from_i48(97)
    );
    assert_eq!(
        module.byte(&[abc, Value::from_i48(1)]).expect("byte 1"),
        Value::from_i48(98)
    );
    assert_eq!(
        module.byte(&[abc, Value::from_i48(-1)]).expect("byte -1"),
        Value::from_i48(99)
    );
    assert_eq!(
        module.byte(&[abc, Value::from_i48(-3)]).expect("byte -3"),
        Value::from_i48(97)
    );
    for index in [-4_i64, 3, 100] {
        assert_eq!(
            module
                .byte(&[abc, Value::from_i48(index)])
                .expect("byte out of bounds"),
            Value::NIL,
            "index={index}"
        );
    }
    assert_eq!(module.byte(&[empty]).expect("empty byte"), Value::NIL);
    assert_error(module.byte(&[]), "string.byte expects 1 or 2 arguments");
    assert_error(
        module.byte(&[abc, Value::from_i48(0), Value::from_i48(1)]),
        "string.byte expects 1 or 2 arguments",
    );
    assert_error(
        module.byte(&[Value::from_i48(1)]),
        "string.byte expects a string",
    );
    assert_error(
        module.byte(&[abc, Value::from_f64(0.0)]),
        "string.byte expects an int",
    );
    assert_error(
        module.byte(&[abc, Value::NIL]),
        "string.byte expects an int",
    );

    assert_eq!(
        string_bytes(module.char(&mut context, &[]).expect("empty char")),
        b""
    );
    let letters = module
        .char(
            &mut context,
            &[
                Value::from_i48(65),
                Value::from_i48(66),
                Value::from_i48(67),
            ],
        )
        .expect("char ABC");
    assert_eq!(string_bytes(letters), b"ABC");
    let extremes = module
        .char(&mut context, &[Value::from_i48(0), Value::from_i48(255)])
        .expect("char extremes");
    assert_eq!(string_bytes(extremes), [0, 255]);
    let high_byte = module
        .char(&mut context, &[Value::from_i48(0xE9)])
        .expect("char single byte");
    assert_eq!(string_bytes(high_byte), [0xE9]);
    let long_args: Vec<Value> = (0..70).map(|_| Value::from_i48(65)).collect();
    let long = module
        .char(&mut context, &long_args)
        .expect("char long string");
    assert_eq!(string_bytes(long), vec![b'A'; 70]);

    for args in [
        vec![Value::from_i48(-1)],
        vec![Value::from_i48(256)],
        vec![Value::from_i48(65), Value::from_i48(300)],
        vec![Value::from_f64(65.0)],
        vec![Value::NIL],
        vec![abc],
    ] {
        assert_error(
            module.char(&mut context, &args),
            "string.char expects byte values 0..=255",
        );
    }

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
