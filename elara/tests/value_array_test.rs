use core::mem::size_of;
use core::ptr::null_mut;

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{
    ArrayError, GcHeader, ObjArray, Value, array_contains, array_from_values, array_get, array_len,
    array_set, array_write_index,
};

fn assert_array_error<T: core::fmt::Debug>(result: Result<T, ArrayError>, message: &str) {
    let error = result.expect_err("expected array error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

#[test]
fn array_indexing_normalizes_negative_reads_appends_at_len_and_rejects_out_of_bounds() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();

    let array = array_from_values(
        &[Value::from_i48(10), Value::from_i48(20)],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("array literal");
    let other = array_from_values(
        &[Value::from_i48(10), Value::from_i48(20)],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("second array literal");
    let array_ptr = array.as_obj().cast::<ObjArray>();

    assert_eq!(array_len(array).expect("array length"), Value::from_i48(2));
    assert_eq!(array_len(other).expect("other length"), Value::from_i48(2));
    assert_eq!(
        array_get(array, Value::from_i48(0)).expect("read 0"),
        Value::from_i48(10)
    );
    assert_eq!(
        array_get(array, Value::from_i48(-1)).expect("read -1"),
        Value::from_i48(20)
    );
    assert_eq!(
        array_get(array, Value::from_i48(-2)).expect("read -2"),
        Value::from_i48(10)
    );
    assert_eq!(
        array_get(array, Value::from_i48(2)).expect("read past end"),
        Value::NIL
    );
    assert_eq!(
        array_get(array, Value::from_i48(-3)).expect("read before start"),
        Value::NIL
    );
    assert_array_error(
        array_get(array, Value::from_f64(-1.0)),
        "Array index must be an int, got float",
    );
    assert_array_error(
        array_get(array, Value::NIL),
        "Array index must be an int, got nil",
    );

    assert!(array_contains(array, Value::from_i48(20)).expect("contains int"));
    assert!(array_contains(array, Value::from_f64(20.0)).expect("contains float int"));
    assert!(!array_contains(array, Value::from_i48(99)).expect("missing element"));
    assert!(array.val_equal(array));
    assert!(!array.val_equal(other));

    array_set(array, Value::from_i48(0), Value::from_i48(11), &mut alloc).expect("replace 0");
    array_set(array, Value::from_i48(-1), Value::from_i48(21), &mut alloc).expect("replace -1");
    assert_eq!(
        array_get(array, Value::from_i48(0)).expect("read replaced"),
        Value::from_i48(11)
    );
    assert_eq!(
        array_get(array, Value::from_i48(-1)).expect("read replaced -1"),
        Value::from_i48(21)
    );
    // SAFETY: `array_ptr` points to the live ObjArray allocated above.
    unsafe {
        assert_eq!((*array_ptr).version, 0);
        assert_eq!((*array_ptr).len, 2);
    }

    assert_eq!(
        array_write_index(array, Value::from_i48(2)).expect("append index"),
        2
    );
    assert_eq!(
        array_write_index(array, Value::from_i48(-1)).expect("negative write index"),
        1
    );
    array_set(array, Value::from_i48(2), Value::from_i48(30), &mut alloc).expect("append at len");
    assert_eq!(
        array_len(array).expect("length after append"),
        Value::from_i48(3)
    );
    assert_eq!(
        array_get(array, Value::from_i48(2)).expect("read appended"),
        Value::from_i48(30)
    );
    // SAFETY: `array_ptr` points to the live ObjArray allocated above.
    unsafe {
        assert_eq!((*array_ptr).version, 1);
        assert_eq!((*array_ptr).len, 3);
        assert!((*array_ptr).capacity >= 3);
    }

    array_set(array, Value::from_i48(3), Value::from_i48(40), &mut alloc).expect("second append");
    assert_eq!(
        array_len(array).expect("length after second append"),
        Value::from_i48(4)
    );
    assert_eq!(
        array_get(array, Value::from_i48(-1)).expect("read last"),
        Value::from_i48(40)
    );
    // SAFETY: `array_ptr` points to the live ObjArray allocated above.
    unsafe {
        assert_eq!((*array_ptr).version, 2);
    }

    for index in [Value::from_i48(5), Value::from_i48(-6)] {
        assert_array_error(
            array_set(array, index, Value::from_i48(1), &mut alloc),
            "Array index out of bounds",
        );
    }
    assert_array_error(
        array_set(array, Value::NIL, Value::from_i48(1), &mut alloc),
        "Array index must be an int, got nil",
    );
    assert_array_error(
        array_get(Value::from_i48(1), Value::from_i48(0)),
        "Attempt to index int",
    );
    assert_array_error(
        array_len(Value::from_i48(1)),
        "Attempt to get length of int",
    );
    assert_array_error(
        array_contains(Value::from_i48(1), Value::TRUE),
        "Attempt to use 'in' with bool and int",
    );

    // SAFETY: Every object on `all_objects` is an ObjArray allocated through
    // `alloc` above; its data buffer is freed before its header.
    unsafe {
        let mut current = all_objects;
        while !current.is_null() {
            let next = (*current).next;
            let array = current.cast::<ObjArray>();
            if !(*array).data.is_null() {
                alloc.free_bytes(
                    (*array).data.cast::<u8>(),
                    (*array).capacity as usize * size_of::<Value>(),
                );
            }
            alloc.free_bytes(current.cast::<u8>(), size_of::<ObjArray>());
            current = next;
        }
    }
    assert_eq!(alloc.bytes_allocated, 0);
}
