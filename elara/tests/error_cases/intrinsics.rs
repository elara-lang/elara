use core::ptr::null_mut;

use elara::gc::{GC_FIXED, GcAllocator};
use elara::status::ElaraStatus;
use elara::value::{GcHeader, InternPool, ObjString, ObjType, Value};
use elara::vm::{ErrorIntrinsics, ErrorState};

fn string_bytes(value: Value) -> Vec<u8> {
    assert!(
        value.is_obj_type(ObjType::String),
        "expected string payload"
    );
    // SAFETY: The value tag was verified as ObjType::String and points to a
    // live immutable ObjString.
    unsafe { (*value.as_obj().cast::<ObjString>()).as_bytes().to_vec() }
}

pub fn panic_preserves_arbitrary_error_values_and_assert_defaults_to_exact_message() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let intrinsics =
        ErrorIntrinsics::new(&mut alloc, &mut all_objects, &mut pool).expect("error intrinsics");
    let custom_string = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"custom failure")
        .expect("custom failure string");
    let custom_string = Value::from_obj(custom_string.cast::<GcHeader>(), ObjType::String);

    for payload in [
        Value::NIL,
        Value::TRUE,
        Value::from_i48(42),
        Value::from_f64(2.5),
        custom_string,
    ] {
        let error = intrinsics.panic(&[payload]).expect_err("panic raises");
        assert_eq!(error.status, ElaraStatus::ErrRuntime);
        assert_eq!(error.payload, payload);
        assert_eq!(error.message, "");
    }
    for args in [Vec::new(), vec![Value::from_i48(1), Value::from_i48(2)]] {
        let error = intrinsics.panic(&args).expect_err("panic arity error");
        assert_eq!(error.status, ElaraStatus::ErrRuntime);
        assert_eq!(error.message, "panic expects 1 argument");
        assert_eq!(string_bytes(error.payload), b"panic expects 1 argument");
    }

    for condition in [Value::TRUE, Value::from_i48(0), custom_string] {
        assert_eq!(
            intrinsics.assert(&[condition]).expect("truthy assert"),
            condition
        );
        assert_eq!(
            intrinsics
                .assert(&[condition, Value::from_i48(9)])
                .expect("truthy assert with message"),
            condition
        );
    }
    let default_error = intrinsics
        .assert(&[Value::FALSE])
        .expect_err("assert false");
    assert_eq!(default_error.status, ElaraStatus::ErrRuntime);
    assert_eq!(default_error.message, "");
    assert_eq!(default_error.payload, intrinsics.assertion_failed_value());
    assert_eq!(string_bytes(default_error.payload), b"Assertion failed");
    assert_eq!(
        string_bytes(intrinsics.assertion_failed_value()),
        b"Assertion failed"
    );
    // SAFETY: `default_error.payload` is the live interned assertion message.
    unsafe {
        assert_eq!(
            (*default_error.payload.as_obj().cast::<ObjString>())
                .header
                .gc_color,
            GC_FIXED
        );
    }
    let nil_error = intrinsics.assert(&[Value::NIL]).expect_err("assert nil");
    assert_eq!(nil_error.payload, intrinsics.assertion_failed_value());

    for message in [Value::from_i48(7), Value::FALSE, Value::NIL, custom_string] {
        let error = intrinsics
            .assert(&[Value::NIL, message])
            .expect_err("assert custom message");
        assert_eq!(error.status, ElaraStatus::ErrRuntime);
        assert_eq!(error.payload, message);
        assert_eq!(error.message, "");
    }
    for args in [
        Vec::new(),
        vec![Value::TRUE, Value::from_i48(1), Value::from_i48(2)],
    ] {
        let error = intrinsics.assert(&args).expect_err("assert arity error");
        assert_eq!(error.status, ElaraStatus::ErrRuntime);
        assert_eq!(error.message, "assert expects 1 or 2 arguments");
        assert_eq!(
            string_bytes(error.payload),
            b"assert expects 1 or 2 arguments"
        );
    }

    let mut state = ErrorState::new(&mut alloc, &mut all_objects, &mut pool).expect("error state");
    let error = intrinsics
        .panic(&[Value::from_i48(42)])
        .expect_err("panic payload");
    state.record_raised(error, &[]);
    assert_eq!(state.last_status(), ElaraStatus::ErrRuntime);
    assert_eq!(state.last_message(), Value::from_i48(42));
    assert_eq!(state.last_error(), null_mut());
    let error = intrinsics
        .assert(&[Value::FALSE])
        .expect_err("assert failure");
    state.record_raised(error, &[]);
    assert_eq!(state.last_status(), ElaraStatus::ErrRuntime);
    assert_eq!(state.last_message(), intrinsics.assertion_failed_value());
    assert_eq!(
        state.last_error(),
        intrinsics
            .assertion_failed_value()
            .as_obj()
            .cast::<ObjString>()
    );

    // SAFETY: Every object on `all_objects` is an ObjString allocated through
    // `alloc` by the interning pool above.
    unsafe {
        let mut current = all_objects;
        while !current.is_null() {
            let next = (*current).next;
            if (*current).obj_type == ObjType::String {
                let string = current.cast::<ObjString>();
                let bytes = ObjString::alloc_size((*string).byte_len as usize);
                alloc.free_bytes(current.cast::<u8>(), bytes);
            }
            current = next;
        }
    }
    pool.clear_buckets(&mut alloc);
    assert_eq!(alloc.bytes_allocated, 0);
}
