use core::ptr::null_mut;

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::stdlib::{ArrayContext, ArrayError, ArrayModule};
use elara::value::{GcHeader, InternPool, ObjArray, Value};

use super::support::cleanup_objects;

fn assert_error<T: core::fmt::Debug>(result: Result<T, ArrayError>, message: &str) {
    let error = result.expect_err("expected array error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

fn snapshot(value: Value) -> Vec<Value> {
    assert!(value.is_obj_type(elara::value::ObjType::Array));
    // SAFETY: The value tag was verified as ObjType::Array and points to a
    // live ObjArray whose data owns `len` initialized slots.
    unsafe {
        let array = &*value.as_obj().cast::<ObjArray>();
        if array.data.is_null() || array.len == 0 {
            Vec::new()
        } else {
            core::slice::from_raw_parts(array.data, array.len as usize).to_vec()
        }
    }
}

fn expect_ints(value: Value, expected: &[i64]) {
    let actual = snapshot(value);
    let expected: Vec<Value> = expected.iter().map(|n| Value::from_i48(*n)).collect();
    assert_eq!(actual, expected);
}

fn len(value: Value) -> u32 {
    // SAFETY: Caller passes a live ObjArray.
    unsafe { (*value.as_obj().cast::<ObjArray>()).len }
}

fn capacity(value: Value) -> u32 {
    // SAFETY: Caller passes a live ObjArray.
    unsafe { (*value.as_obj().cast::<ObjArray>()).capacity }
}

fn version(value: Value) -> u32 {
    // SAFETY: Caller passes a live ObjArray.
    unsafe { (*value.as_obj().cast::<ObjArray>()).version }
}

pub fn array_helpers_are_zero_based_handle_negative_indexes_and_update_versions() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let mut context = ArrayContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let module = ArrayModule::new();
    let i = Value::from_i48;

    let empty = module.create(&mut context, &[]).expect("new empty");
    expect_ints(empty, &[]);
    assert_eq!((len(empty), capacity(empty), version(empty)), (0, 0, 0));
    let hinted = module.create(&mut context, &[i(10)]).expect("new hinted");
    expect_ints(hinted, &[]);
    assert_eq!(len(hinted), 0);
    assert!(capacity(hinted) >= 10);
    assert_eq!(version(hinted), 0);
    assert_error(
        module.create(&mut context, &[i(-1)]),
        "array.new expects a non-negative capacity",
    );
    assert_error(
        module.create(&mut context, &[Value::from_f64(1.0)]),
        "array.new expects a non-negative capacity",
    );
    assert_error(
        module.create(&mut context, &[i(0), i(0)]),
        "array.new expects 0 or 1 arguments",
    );

    let pushed = module.create(&mut context, &[]).expect("push receiver");
    assert_eq!(
        module
            .push(&mut context, &[pushed, i(10)])
            .expect("push 10"),
        i(1)
    );
    assert_eq!(
        module
            .push(&mut context, &[pushed, i(20)])
            .expect("push 20"),
        i(2)
    );
    assert_eq!(
        module
            .push(&mut context, &[pushed, i(30)])
            .expect("push 30"),
        i(3)
    );
    expect_ints(pushed, &[10, 20, 30]);
    assert_eq!(version(pushed), 3);
    assert_eq!(module.pop(&[pushed]).expect("pop 30"), i(30));
    assert_eq!(version(pushed), 4);
    assert_eq!(module.pop(&[pushed]).expect("pop 20"), i(20));
    assert_eq!(version(pushed), 5);
    assert_eq!(module.pop(&[pushed]).expect("pop 10"), i(10));
    assert_eq!(version(pushed), 6);
    assert_eq!(len(pushed), 0);
    assert_eq!(module.pop(&[pushed]).expect("pop empty"), Value::NIL);
    assert_eq!(version(pushed), 6);
    assert_error(
        module.push(&mut context, &[Value::NIL, i(1)]),
        "array.push expects an array",
    );
    assert_error(
        module.push(&mut context, &[pushed]),
        "array.push expects 2 arguments",
    );
    assert_error(module.pop(&[Value::NIL]), "array.pop expects an array");
    assert_error(
        module.pop(&[pushed, Value::NIL]),
        "array.pop expects 1 argument",
    );
    assert_error(module.pop(&[]), "array.pop expects 1 argument");

    let inserted = module.create(&mut context, &[]).expect("insert receiver");
    assert_eq!(
        module
            .insert(&mut context, &[inserted, i(0), i(1)])
            .expect("insert 1"),
        Value::NIL
    );
    module
        .insert(&mut context, &[inserted, i(1), i(2)])
        .expect("insert 2");
    module
        .insert(&mut context, &[inserted, i(0), i(3)])
        .expect("insert 3");
    expect_ints(inserted, &[3, 1, 2]);
    assert_eq!(version(inserted), 3);
    module
        .insert(&mut context, &[inserted, i(-1), i(4)])
        .expect("insert negative");
    expect_ints(inserted, &[3, 1, 4, 2]);
    module
        .insert(&mut context, &[inserted, i(4), i(5)])
        .expect("insert at len");
    module
        .insert(&mut context, &[inserted, i(-5), i(6)])
        .expect("insert negative len");
    expect_ints(inserted, &[6, 3, 1, 4, 2, 5]);
    assert_eq!(version(inserted), 6);
    assert_error(
        module.insert(&mut context, &[inserted, i(7), i(0)]),
        "Array index out of bounds",
    );
    assert_error(
        module.insert(&mut context, &[inserted, i(-7), i(0)]),
        "Array index out of bounds",
    );
    assert_error(
        module.insert(&mut context, &[inserted, Value::from_f64(0.0), i(0)]),
        "Array index must be an int, got float",
    );
    assert_error(
        module.insert(&mut context, &[Value::NIL, i(0), i(0)]),
        "array.insert expects an array",
    );
    assert_error(
        module.insert(&mut context, &[inserted, i(0)]),
        "array.insert expects 3 arguments",
    );
    assert_eq!(version(inserted), 6);

    let removed = module.create(&mut context, &[]).expect("remove receiver");
    for value in [10, 20, 30] {
        module
            .push(&mut context, &[removed, i(value)])
            .expect("seed");
    }
    assert_eq!(module.remove(&[removed, i(0)]).expect("remove 0"), i(10));
    expect_ints(removed, &[20, 30]);
    assert_eq!(module.remove(&[removed, i(-1)]).expect("remove -1"), i(30));
    expect_ints(removed, &[20]);
    assert_eq!(module.remove(&[removed, i(0)]).expect("remove last"), i(20));
    expect_ints(removed, &[]);
    assert_eq!(version(removed), 6);
    assert_error(module.remove(&[removed, i(0)]), "Array index out of bounds");
    assert_error(
        module.remove(&[removed, i(-1)]),
        "Array index out of bounds",
    );
    assert_error(
        module.remove(&[removed, Value::NIL]),
        "Array index must be an int, got nil",
    );
    assert_error(
        module.remove(&[Value::NIL, i(0)]),
        "array.remove expects an array",
    );
    assert_error(
        module.remove(&[removed]),
        "array.remove expects 2 arguments",
    );
    assert_eq!(version(removed), 6);

    let source = module.create(&mut context, &[]).expect("slice source");
    for value in 0..5 {
        module
            .push(&mut context, &[source, i(value)])
            .expect("seed");
    }
    for (args, expected) in [
        (vec![i(1), i(4)], vec![1, 2, 3]),
        (vec![i(0)], vec![0, 1, 2, 3, 4]),
        (vec![i(2)], vec![2, 3, 4]),
        (vec![i(-3)], vec![2, 3, 4]),
        (vec![i(1), i(-1)], vec![1, 2, 3]),
        (vec![i(-100), i(100)], vec![0, 1, 2, 3, 4]),
        (vec![i(4), i(2)], vec![]),
        (vec![i(3), i(3)], vec![]),
        (vec![i(-1), i(-2)], vec![]),
    ] {
        let mut call_args = vec![source];
        call_args.extend(args);
        let result = module.slice(&mut context, &call_args).expect("slice");
        expect_ints(result, &expected);
        assert_eq!(version(result), 0);
        assert_ne!(result.as_obj() as usize, source.as_obj() as usize);
    }
    assert_error(
        module.slice(&mut context, &[source, Value::from_f64(0.0)]),
        "Array index must be an int, got float",
    );
    assert_error(
        module.slice(&mut context, &[source, i(0), Value::NIL]),
        "Array index must be an int, got nil",
    );
    assert_error(
        module.slice(&mut context, &[Value::NIL, i(0)]),
        "array.slice expects an array",
    );
    assert_error(
        module.slice(&mut context, &[source]),
        "array.slice expects 2 or 3 arguments",
    );

    let copied_source = module.create(&mut context, &[]).expect("copy source");
    module
        .push(&mut context, &[copied_source, i(1)])
        .expect("push 1");
    module
        .push(&mut context, &[copied_source, i(2)])
        .expect("push 2");
    let copied = module.copy(&mut context, &[copied_source]).expect("copy");
    expect_ints(copied, &[1, 2]);
    assert_eq!(version(copied), 0);
    assert_ne!(copied.as_obj() as usize, copied_source.as_obj() as usize);
    module
        .push(&mut context, &[copied_source, i(3)])
        .expect("mutate source");
    expect_ints(copied, &[1, 2]);
    expect_ints(copied_source, &[1, 2, 3]);
    assert_error(
        module.copy(&mut context, &[Value::NIL]),
        "array.copy expects an array",
    );
    assert_error(
        module.copy(&mut context, &[]),
        "array.copy expects 1 argument",
    );

    let cleared = module.create(&mut context, &[]).expect("clear receiver");
    module.push(&mut context, &[cleared, i(1)]).expect("seed");
    module.push(&mut context, &[cleared, i(2)]).expect("seed");
    assert_eq!(module.clear(&[cleared]).expect("clear"), Value::NIL);
    expect_ints(cleared, &[]);
    assert_eq!(version(cleared), 3);
    assert_eq!(module.clear(&[cleared]).expect("clear empty"), Value::NIL);
    assert_eq!(version(cleared), 4);
    assert_error(module.clear(&[Value::NIL]), "array.clear expects an array");
    assert_error(module.clear(&[]), "array.clear expects 1 argument");

    let left = module.create(&mut context, &[]).expect("concat left");
    let right = module.create(&mut context, &[]).expect("concat right");
    module.push(&mut context, &[left, i(1)]).expect("seed");
    module.push(&mut context, &[left, i(2)]).expect("seed");
    module.push(&mut context, &[right, i(3)]).expect("seed");
    module.push(&mut context, &[right, i(4)]).expect("seed");
    let joined = module.concat(&mut context, &[left, right]).expect("concat");
    expect_ints(joined, &[1, 2, 3, 4]);
    assert_eq!(version(joined), 0);
    assert_ne!(joined.as_obj() as usize, left.as_obj() as usize);
    let concatenated_empty = module
        .concat(&mut context, &[empty, empty])
        .expect("concat empty");
    expect_ints(concatenated_empty, &[]);
    assert_eq!(version(concatenated_empty), 0);
    assert_error(
        module.concat(&mut context, &[left, Value::NIL]),
        "array.concat expects an array",
    );
    assert_error(
        module.concat(&mut context, &[Value::NIL, right]),
        "array.concat expects an array",
    );
    assert_error(
        module.concat(&mut context, &[left]),
        "array.concat expects 2 arguments",
    );
    assert_error(
        module.concat(&mut context, &[left, right, empty]),
        "array.concat expects 2 arguments",
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
