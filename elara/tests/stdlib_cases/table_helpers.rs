use core::ptr::null_mut;

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::stdlib::{TableContext, TableError, TableModule};
use elara::value::{
    GcHeader, InternPool, ObjArray, ObjTable, ObjType, Value, table_contains, table_entries,
    table_from_entries,
};

use super::support::{cleanup_objects, intern_value};

fn assert_error<T: core::fmt::Debug>(result: Result<T, TableError>, message: &str) {
    let error = result.expect_err("expected table error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

fn array_values(value: Value) -> Vec<Value> {
    assert!(value.is_obj_type(ObjType::Array));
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

fn table_count(value: Value) -> u32 {
    // SAFETY: Caller passes a live ObjTable.
    unsafe { (*value.as_obj().cast::<ObjTable>()).count }
}

fn table_version(value: Value) -> u32 {
    // SAFETY: Caller passes a live ObjTable.
    unsafe { (*value.as_obj().cast::<ObjTable>()).version }
}

pub fn table_helpers_preserve_iteration_order_and_respect_frozen_and_valid_keys() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let key_a = intern_value(&mut pool, &mut alloc, &mut all_objects, b"a");
    let key_b = intern_value(&mut pool, &mut alloc, &mut all_objects, b"b");
    let key_c = intern_value(&mut pool, &mut alloc, &mut all_objects, b"c");
    let key_d = intern_value(&mut pool, &mut alloc, &mut all_objects, b"d");
    let key_x = intern_value(&mut pool, &mut alloc, &mut all_objects, b"x");
    let module = TableModule::new();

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
    .expect("table");
    let clearable = table_from_entries(
        &[(key_a, Value::from_i48(1)), (key_b, Value::from_i48(2))],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("clearable table");
    let frozen = table_from_entries(
        &[(key_a, Value::from_i48(1))],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("frozen table");
    let frozen_empty =
        table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("frozen empty table");
    let meta = table_from_entries(
        &[(key_x, Value::from_i48(9))],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("meta table");
    let target = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("target table");
    let empty = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("empty table");
    let mut context = TableContext::new(&mut alloc, &mut all_objects, &mut pool, 0);

    let entries = table_entries(table).expect("entries");
    assert_eq!(entries.len(), 3);
    let expected_keys: Vec<Value> = entries.iter().map(|(key, _)| *key).collect();
    let expected_values: Vec<Value> = entries.iter().map(|(_, value)| *value).collect();
    let keys = module.keys(&mut context, &[table]).expect("keys");
    let values = module.values(&mut context, &[table]).expect("values");
    assert_eq!(array_values(keys), expected_keys);
    assert_eq!(array_values(values), expected_values);
    let keys_again = module.keys(&mut context, &[table]).expect("keys again");
    let values_again = module.values(&mut context, &[table]).expect("values again");
    assert_eq!(array_values(keys_again), expected_keys);
    assert_eq!(array_values(values_again), expected_values);
    assert!(array_values(module.keys(&mut context, &[empty]).expect("empty keys")).is_empty());
    assert!(array_values(module.values(&mut context, &[empty]).expect("empty values")).is_empty());

    let before_delete = table_version(table);
    assert_eq!(
        module
            .delete(&mut context, &[table, key_b])
            .expect("delete"),
        Value::TRUE
    );
    assert_eq!(table_version(table), before_delete + 1);
    assert!(!table_contains(table, key_b).expect("deleted key absent"));
    let after_delete = table_entries(table).expect("entries after delete");
    let expected_keys: Vec<Value> = after_delete.iter().map(|(key, _)| *key).collect();
    let expected_values: Vec<Value> = after_delete.iter().map(|(_, value)| *value).collect();
    assert_eq!(
        array_values(
            module
                .keys(&mut context, &[table])
                .expect("keys after delete")
        ),
        expected_keys
    );
    assert_eq!(
        array_values(
            module
                .values(&mut context, &[table])
                .expect("values after delete")
        ),
        expected_values
    );
    let after_delete_version = table_version(table);
    assert_eq!(
        module
            .delete(&mut context, &[table, key_b])
            .expect("delete absent"),
        Value::FALSE
    );
    assert_eq!(
        module
            .delete(&mut context, &[table, key_d])
            .expect("delete missing"),
        Value::FALSE
    );
    assert_eq!(table_version(table), after_delete_version);
    assert_error(
        module.delete(&mut context, &[table, Value::NIL]),
        "Invalid table key: nil or NaN",
    );
    assert_error(
        module.delete(&mut context, &[table, Value::from_f64(f64::NAN)]),
        "Invalid table key: nil or NaN",
    );

    let before_clear = table_version(clearable);
    assert_eq!(module.clear(&[clearable]).expect("clear"), Value::NIL);
    assert_eq!(table_count(clearable), 0);
    assert_eq!(table_version(clearable), before_clear + 1);
    assert!(
        array_values(
            module
                .keys(&mut context, &[clearable])
                .expect("cleared keys")
        )
        .is_empty()
    );
    let after_clear = table_version(clearable);
    assert_eq!(module.clear(&[clearable]).expect("clear empty"), Value::NIL);
    assert_eq!(table_version(clearable), after_clear);

    assert_eq!(
        module.is_frozen(&[frozen]).expect("is_frozen false"),
        Value::FALSE
    );
    assert_eq!(module.freeze(&[frozen]).expect("freeze"), frozen);
    assert_eq!(
        module.is_frozen(&[frozen]).expect("is_frozen true"),
        Value::TRUE
    );
    assert_eq!(module.freeze(&[frozen]).expect("freeze idempotent"), frozen);
    assert_eq!(
        module.is_frozen(&[frozen]).expect("still frozen"),
        Value::TRUE
    );
    assert_eq!(
        module.freeze(&[frozen_empty]).expect("freeze empty"),
        frozen_empty
    );
    assert_error(
        module.delete(&mut context, &[frozen, key_a]),
        "Cannot modify frozen table",
    );
    assert_error(module.clear(&[frozen]), "Cannot modify frozen table");
    assert_error(module.clear(&[frozen_empty]), "Cannot modify frozen table");
    assert_error(
        module.set_metatable(&[frozen, meta]),
        "Cannot modify frozen table",
    );
    assert_eq!(
        module.get_metatable(&[frozen]).expect("frozen meta"),
        Value::NIL
    );

    assert_eq!(
        module.get_metatable(&[target]).expect("no meta"),
        Value::NIL
    );
    assert_eq!(
        module.set_metatable(&[target, meta]).expect("set meta"),
        target
    );
    assert_eq!(module.get_metatable(&[target]).expect("meta"), meta);
    assert_eq!(
        module
            .set_metatable(&[target, Value::NIL])
            .expect("clear meta"),
        target
    );
    assert_eq!(
        module.get_metatable(&[target]).expect("cleared meta"),
        Value::NIL
    );
    assert_error(
        module.set_metatable(&[target, Value::from_i48(1)]),
        "Metatable must be a table or nil",
    );

    assert_error(
        module.keys(&mut context, &[]),
        "table.keys expects 1 argument",
    );
    assert_error(
        module.keys(&mut context, &[table, table]),
        "table.keys expects 1 argument",
    );
    assert_error(
        module.keys(&mut context, &[Value::NIL]),
        "table.keys expects a table",
    );
    assert_error(
        module.values(&mut context, &[]),
        "table.values expects 1 argument",
    );
    assert_error(
        module.values(&mut context, &[table, table]),
        "table.values expects 1 argument",
    );
    assert_error(
        module.values(&mut context, &[Value::NIL]),
        "table.values expects a table",
    );
    assert_error(
        module.set_metatable(&[target]),
        "table.set_metatable expects 2 arguments",
    );
    assert_error(
        module.set_metatable(&[Value::NIL, meta]),
        "table.set_metatable expects a table",
    );
    assert_error(
        module.get_metatable(&[]),
        "table.get_metatable expects 1 argument",
    );
    assert_error(
        module.get_metatable(&[Value::NIL]),
        "table.get_metatable expects a table",
    );
    assert_error(module.freeze(&[]), "table.freeze expects 1 argument");
    assert_error(module.freeze(&[Value::NIL]), "table.freeze expects a table");
    assert_error(module.is_frozen(&[]), "table.is_frozen expects 1 argument");
    assert_error(
        module.is_frozen(&[Value::NIL]),
        "table.is_frozen expects a table",
    );
    assert_error(
        module.delete(&mut context, &[table]),
        "table.delete expects 2 arguments",
    );
    assert_error(
        module.delete(&mut context, &[Value::NIL, key_a]),
        "table.delete expects a table",
    );
    assert_error(module.clear(&[]), "table.clear expects 1 argument");
    assert_error(module.clear(&[Value::NIL]), "table.clear expects a table");

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
