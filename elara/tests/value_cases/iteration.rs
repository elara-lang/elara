use core::ptr::null_mut;

use elara::compiler::{IterableItem, IterableIterator, IterableValue};
use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{
    GcHeader, InternPool, TableError, Value, array_from_values, array_set, table_from_entries,
    table_set,
};

use super::table_support::{cleanup_objects, intern_value};

pub fn iteration_detects_array_and_table_structural_mutation() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let key_a = intern_value(&mut pool, &mut alloc, &mut all_objects, b"a");
    let key_b = intern_value(&mut pool, &mut alloc, &mut all_objects, b"b");
    let key_c = intern_value(&mut pool, &mut alloc, &mut all_objects, b"c");
    let key_missing = intern_value(&mut pool, &mut alloc, &mut all_objects, b"missing");
    let mut table_invoke = |_: Value, _: &[Value]| -> Result<Value, TableError> {
        panic!("unexpected table metamethod invocation")
    };

    let array = array_from_values(
        &[Value::from_i48(10), Value::from_i48(20)],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("array literal");
    let mut array_iterator = IterableIterator::new(array, false).expect("array iterator");
    assert_eq!(
        array_iterator.next_item().expect("first array item"),
        Some(IterableItem {
            key: None,
            value: IterableValue::Value(Value::from_i48(10)),
        })
    );
    array_set(array, Value::from_i48(1), Value::from_i48(25), &mut alloc)
        .expect("array replacement");
    assert_eq!(
        array_iterator
            .next_item()
            .expect("replacement is not structural"),
        Some(IterableItem {
            key: None,
            value: IterableValue::Value(Value::from_i48(25)),
        })
    );
    assert_eq!(array_iterator.next_item().expect("array end"), None);

    let mut append_iterator = IterableIterator::new(array, false).expect("array append iterator");
    assert!(
        append_iterator
            .next_item()
            .expect("first array item")
            .is_some()
    );
    array_set(array, Value::from_i48(2), Value::from_i48(30), &mut alloc).expect("array append");
    let error = append_iterator
        .next_item()
        .expect_err("array append must be detected");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "Array modified during iteration");

    let mut bounds_iterator = IterableIterator::new(array, false).expect("array bounds iterator");
    assert!(bounds_iterator.next_item().expect("first item").is_some());
    let error = array_set(array, Value::from_i48(10), Value::from_i48(99), &mut alloc)
        .expect_err("out of bounds write");
    assert_eq!(error.message, "Array index out of bounds");
    assert_eq!(
        bounds_iterator
            .next_item()
            .expect("failed write must not bump version"),
        Some(IterableItem {
            key: None,
            value: IterableValue::Value(Value::from_i48(25)),
        })
    );

    let table = table_from_entries(
        &[
            (key_a, Value::from_i48(1)),
            (key_b, Value::from_i48(2)),
            (key_c, Value::from_i48(3)),
        ],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("table literal");
    let replace_iterator = IterableIterator::new(table, true).expect("table iterator");
    table_set(
        table,
        key_b,
        Value::from_i48(22),
        &mut alloc,
        &mut table_invoke,
    )
    .expect("table replacement");
    let items = replace_iterator
        .collect_items()
        .expect("replacement is not structural");
    assert_eq!(items.len(), 3);
    assert!(items.iter().any(|item| {
        item.key
            .and_then(IterableValue::as_value)
            .is_some_and(|key| key == key_b)
            && item.value.as_value() == Some(Value::from_i48(22))
    }));

    let noop_iterator = IterableIterator::new(table, true).expect("table noop iterator");
    table_set(
        table,
        key_missing,
        Value::NIL,
        &mut alloc,
        &mut table_invoke,
    )
    .expect("missing nil assignment");
    assert_eq!(
        noop_iterator
            .collect_items()
            .expect("missing nil is not structural")
            .len(),
        3
    );

    let mut insert_iterator = IterableIterator::new(table, true).expect("table insert iterator");
    assert!(
        insert_iterator
            .next_item()
            .expect("first table item")
            .is_some()
    );
    table_set(
        table,
        key_missing,
        Value::from_i48(4),
        &mut alloc,
        &mut table_invoke,
    )
    .expect("table insert");
    let error = insert_iterator
        .next_item()
        .expect_err("table insert must be detected");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "Table modified during iteration");

    let mut delete_iterator = IterableIterator::new(table, true).expect("table delete iterator");
    assert!(
        delete_iterator
            .next_item()
            .expect("first table item")
            .is_some()
    );
    table_set(table, key_a, Value::NIL, &mut alloc, &mut table_invoke).expect("table delete");
    let error = delete_iterator
        .next_item()
        .expect_err("table delete must be detected");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "Table modified during iteration");

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
