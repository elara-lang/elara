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

pub fn string_indexing_and_length_are_zero_based_byte_based_and_immutable() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let hello = intern_value(&mut pool, &mut alloc, &mut all_objects, b"hello");
    let utf8 = intern_value(&mut pool, &mut alloc, &mut all_objects, "é".as_bytes());
    let empty = intern_value(&mut pool, &mut alloc, &mut all_objects, b"");

    let mut context = StringContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let module = StringModule::new();

    assert_eq!(module.len(&[hello]).expect("len hello"), Value::from_i48(5));
    assert_eq!(module.len(&[utf8]).expect("len utf8"), Value::from_i48(2));
    assert_eq!(module.len(&[empty]).expect("len empty"), Value::from_i48(0));
    assert_error(module.len(&[]), "string.len expects 1 argument");
    assert_error(module.len(&[hello, empty]), "string.len expects 1 argument");
    assert_error(
        module.len(&[Value::from_i48(1)]),
        "string.len expects a string",
    );

    for (index, expected) in [(0, b"h".as_slice()), (4, b"o"), (-1, b"o"), (-5, b"h")] {
        let value = module
            .index(&mut context, hello, Value::from_i48(index))
            .expect("string index");
        assert_eq!(string_bytes(value), expected, "index={index}");
    }
    for index in [-6_i64, 5, 100] {
        assert_eq!(
            module
                .index(&mut context, hello, Value::from_i48(index))
                .expect("out of bounds index"),
            Value::NIL,
            "index={index}"
        );
    }
    assert_error(
        module.index(&mut context, hello, Value::from_f64(1.0)),
        "String index must be an int, got float",
    );
    assert_error(
        module.index(&mut context, hello, Value::NIL),
        "String index must be an int, got nil",
    );
    assert_error(
        module.index(&mut context, hello, utf8),
        "String index must be an int, got string",
    );
    assert_error(
        module.index(&mut context, Value::from_i48(1), Value::from_i48(0)),
        "Attempt to index int",
    );

    let first = module
        .index(&mut context, utf8, Value::from_i48(0))
        .expect("utf8 byte 0");
    let second = module
        .index(&mut context, utf8, Value::from_i48(1))
        .expect("utf8 byte 1");
    assert_eq!(string_bytes(first), [0xC3]);
    assert_eq!(string_bytes(second), [0xA9]);
    assert_eq!(string_bytes(utf8), "é".as_bytes());

    assert_error(
        module.set_index(hello, Value::from_i48(0), Value::from_i48(1)),
        "Cannot modify string",
    );
    assert_eq!(string_bytes(hello), b"hello");
    assert_eq!(
        module.len(&[hello]).expect("len unchanged"),
        Value::from_i48(5)
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
