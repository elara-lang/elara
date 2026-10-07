use core::ptr::null_mut;

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::stdlib::{TableContext, TableError, TableModule};
use elara::value::{
    GcHeader, InternPool, ObjTable, Value, table_contains, table_entries, table_from_entries,
    table_set_metatable,
};

use super::support::{cleanup_objects, intern_value};

fn assert_error<T: core::fmt::Debug>(result: Result<T, TableError>, message: &str) {
    let error = result.expect_err("expected table error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

fn table_count(value: Value) -> u32 {
    // SAFETY: Caller passes a live ObjTable.
    unsafe { (*value.as_obj().cast::<ObjTable>()).count }
}

fn entry_value(table: Value, key: Value) -> Option<Value> {
    table_entries(table)
        .expect("entries")
        .into_iter()
        .find(|(candidate, _)| candidate.val_equal(key))
        .map(|(_, value)| value)
}

pub fn table_clone_copies_entries_and_metatable_but_not_frozen_flag() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let key_a = intern_value(&mut pool, &mut alloc, &mut all_objects, b"a");
    let key_b = intern_value(&mut pool, &mut alloc, &mut all_objects, b"b");
    let key_x = intern_value(&mut pool, &mut alloc, &mut all_objects, b"x");
    let module = TableModule::new();

    let nested = table_from_entries(
        &[(key_x, Value::from_i48(7))],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("nested table");
    let meta = table_from_entries(
        &[(key_x, Value::from_i48(9))],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("metatable");
    let original = table_from_entries(
        &[(key_a, Value::from_i48(1)), (key_b, nested)],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("original table");
    table_set_metatable(original, meta).expect("original metatable");
    module.freeze(&[original]).expect("freeze original");
    let plain = table_from_entries(
        &[(key_a, Value::from_i48(5))],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("plain table");
    let empty = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("empty table");
    let mut context = TableContext::new(&mut alloc, &mut all_objects, &mut pool, 0);

    let cloned = module.clone(&mut context, &[original]).expect("clone");
    assert_ne!(cloned.as_obj() as usize, original.as_obj() as usize);
    assert_eq!(table_count(cloned), table_count(original));
    assert_eq!(entry_value(cloned, key_a), Some(Value::from_i48(1)));
    assert_eq!(entry_value(cloned, key_b), Some(nested));
    assert_eq!(
        module.get_metatable(&[cloned]).expect("clone metatable"),
        meta
    );
    assert_eq!(
        module.is_frozen(&[original]).expect("original frozen"),
        Value::TRUE
    );
    assert_eq!(
        module.is_frozen(&[cloned]).expect("clone not frozen"),
        Value::FALSE
    );
    assert_eq!(
        module
            .delete(&mut context, &[cloned, key_a])
            .expect("clone delete"),
        Value::TRUE
    );
    assert!(!table_contains(cloned, key_a).expect("clone entry removed"));
    assert!(table_contains(original, key_a).expect("original unchanged"));
    assert!(table_contains(original, key_b).expect("original nested unchanged"));

    let plain_cloned = module.clone(&mut context, &[plain]).expect("clone plain");
    assert_eq!(entry_value(plain_cloned, key_a), Some(Value::from_i48(5)));
    assert_eq!(
        module
            .get_metatable(&[plain_cloned])
            .expect("plain clone meta"),
        Value::NIL
    );
    assert_eq!(
        module
            .is_frozen(&[plain_cloned])
            .expect("plain clone not frozen"),
        Value::FALSE
    );
    let empty_cloned = module.clone(&mut context, &[empty]).expect("clone empty");
    assert_eq!(table_count(empty_cloned), 0);
    assert_eq!(
        module
            .get_metatable(&[empty_cloned])
            .expect("empty clone meta"),
        Value::NIL
    );
    assert_eq!(
        module
            .is_frozen(&[empty_cloned])
            .expect("empty clone not frozen"),
        Value::FALSE
    );

    assert_error(
        module.clone(&mut context, &[]),
        "table.clone expects 1 argument",
    );
    assert_error(
        module.clone(&mut context, &[original, original]),
        "table.clone expects 1 argument",
    );
    assert_error(
        module.clone(&mut context, &[Value::NIL]),
        "table.clone expects a table",
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
