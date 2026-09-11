use core::ptr::null_mut;

use elara::compiler::{IterableIterator, compile_module};
use elara::gc::GcAllocator;
use elara::parser::parse_module;
use elara::value::{
    GcHeader, InternPool, ObjTable, ObjTuple, ObjType, TableError, Value, table_contains,
    table_entries, table_from_entries, table_get, table_len, table_set, table_set_metatable,
};

use super::table_support::{assert_table_error, cleanup_objects, intern_value};

pub fn table_literals_computed_keys_nil_deletion_frozen_tables_and_key_validation() {
    let module =
        parse_module("let a = 1\nlet b = 2\nlet map = { a: 1, \"b\": 2, [a + 1]: 3, b }\n")
            .expect("table literal with string key parses");
    compile_module(&module).expect("table literal compiles");

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let key_a = intern_value(&mut pool, &mut alloc, &mut all_objects, b"a");
    let key_b = intern_value(&mut pool, &mut alloc, &mut all_objects, b"b");
    let key_missing = intern_value(&mut pool, &mut alloc, &mut all_objects, b"missing");
    let tuple = ObjTuple::from_values(
        &mut alloc,
        &mut all_objects,
        0,
        &[Value::from_i48(1), Value::from_i48(2)],
    )
    .expect("tuple");
    let tuple_value = Value::from_obj(tuple.cast::<GcHeader>(), ObjType::Tuple);
    let mut invoke = |_: Value, _: &[Value]| -> Result<Value, TableError> {
        panic!("unexpected metamethod invocation")
    };

    let table = table_from_entries(
        &[
            (key_a, Value::from_i48(1)),
            (key_b, Value::from_i48(2)),
            (Value::from_i48(7), Value::from_i48(3)),
            (key_a, Value::from_i48(4)),
        ],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("table literal");
    let table_ptr = table.as_obj().cast::<ObjTable>();
    assert_eq!(table_len(table).expect("length"), Value::from_i48(3));
    assert_eq!(
        table_get(table, key_a, &mut invoke).expect("a"),
        Value::from_i48(4)
    );
    assert_eq!(
        table_get(table, key_b, &mut invoke).expect("b"),
        Value::from_i48(2)
    );
    assert_eq!(
        table_get(table, Value::from_i48(7), &mut invoke).expect("computed"),
        Value::from_i48(3)
    );
    assert_eq!(
        table_get(table, key_missing, &mut invoke).expect("missing"),
        Value::NIL
    );
    assert!(table_contains(table, key_a).expect("contains a"));
    assert!(!table_contains(table, key_missing).expect("missing key"));
    let entries = table_entries(table).expect("entries");
    assert_eq!(entries.len(), 3);
    let iterated: Vec<_> = IterableIterator::new(table, true)
        .expect("table iterator")
        .collect_items()
        .expect("table items")
        .into_iter()
        .map(|item| {
            (
                item.key.expect("key").as_value().expect("key value"),
                item.value.as_value().expect("value"),
            )
        })
        .collect();
    assert_eq!(iterated, entries);
    // SAFETY: `table_ptr` points to the live table allocated above.
    unsafe {
        assert_eq!((*table_ptr).version, 0);
        assert_eq!((*table_ptr).flags, 0);
    }

    table_set(table, key_a, Value::from_i48(5), &mut alloc, &mut invoke).expect("replace");
    assert_eq!(
        table_get(table, key_a, &mut invoke).expect("replaced"),
        Value::from_i48(5)
    );
    // SAFETY: `table_ptr` points to the live table allocated above.
    unsafe {
        assert_eq!((*table_ptr).version, 0);
    }
    table_set(table, key_b, Value::NIL, &mut alloc, &mut invoke).expect("delete b");
    assert_eq!(
        table_len(table).expect("length after delete"),
        Value::from_i48(2)
    );
    assert!(!table_contains(table, key_b).expect("deleted key"));
    // SAFETY: `table_ptr` points to the live table allocated above.
    unsafe {
        assert_eq!((*table_ptr).version, 1);
    }
    table_set(table, key_b, Value::NIL, &mut alloc, &mut invoke).expect("missing nil");
    // SAFETY: `table_ptr` points to the live table allocated above.
    unsafe {
        assert_eq!((*table_ptr).version, 1);
    }
    table_set(table, key_b, Value::from_i48(8), &mut alloc, &mut invoke).expect("insert b");
    assert_eq!(
        table_get(table, key_b, &mut invoke).expect("reinserted"),
        Value::from_i48(8)
    );
    // SAFETY: `table_ptr` points to the live table allocated above.
    unsafe {
        assert_eq!((*table_ptr).version, 2);
    }
    table_set(table, key_a, Value::NIL, &mut alloc, &mut invoke).expect("delete a");
    // SAFETY: `table_ptr` points to the live table allocated above.
    unsafe {
        assert_eq!((*table_ptr).version, 3);
    }

    for (invalid, message) in [
        (Value::NIL, "Invalid table key: nil or NaN"),
        (Value::from_f64(f64::NAN), "Invalid table key: nil or NaN"),
        (tuple_value, "Invalid table key: tuple"),
    ] {
        assert_table_error(table_get(table, invalid, &mut invoke), message);
        assert_table_error(
            table_set(table, invalid, Value::from_i48(1), &mut alloc, &mut invoke),
            message,
        );
        assert_table_error(table_contains(table, invalid), message);
    }

    let valid_keys = table_from_entries(
        &[
            (Value::TRUE, Value::from_i48(1)),
            (Value::from_f64(1.5), Value::from_i48(2)),
        ],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("valid keys");
    assert_eq!(
        table_get(valid_keys, Value::TRUE, &mut invoke).expect("bool key"),
        Value::from_i48(1)
    );
    assert_eq!(
        table_get(valid_keys, Value::from_f64(1.5), &mut invoke).expect("float key"),
        Value::from_i48(2)
    );

    // SAFETY: `table_ptr` points to the live table allocated above.
    unsafe {
        (*table_ptr).flags |= elara::value::TABLE_FLAG_FROZEN;
    }
    // SAFETY: `table_ptr` points to the live table allocated above.
    let frozen_version = unsafe { (*table_ptr).version };
    assert_table_error(
        table_set(table, key_b, Value::from_i48(9), &mut alloc, &mut invoke),
        "Cannot modify frozen table",
    );
    assert_table_error(
        table_set(table, key_missing, Value::NIL, &mut alloc, &mut invoke),
        "Cannot modify frozen table",
    );
    assert_table_error(
        table_set_metatable(table, Value::NIL),
        "Cannot modify frozen table",
    );
    // SAFETY: `table_ptr` points to the live table allocated above.
    unsafe {
        assert_eq!((*table_ptr).version, frozen_version);
    }
    assert_table_error(
        table_len(Value::from_i48(1)),
        "Attempt to get length of int",
    );
    assert_table_error(
        table_set_metatable(valid_keys, Value::from_i48(1)),
        "Metatable must be a table or nil",
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
