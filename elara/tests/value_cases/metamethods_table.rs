use core::ptr::null_mut;
use std::cell::RefCell;
use std::rc::Rc;

use elara::compiler::{CallError, dispatch_call};
use elara::gc::GcAllocator;
use elara::value::{
    GcHeader, InternPool, ObjTable, ObjType, TABLE_FLAG_WEAK_K, TABLE_FLAG_WEAK_V, TableError,
    Value, table_contains, table_from_entries, table_get, table_get_metatable, table_set,
    table_set_metatable,
};

use super::table_support::{assert_table_error, cleanup_objects, function_value, intern_value};

fn build_index_chain(
    hops: usize,
    key_index: Value,
    key_x: Value,
    alloc: &mut GcAllocator,
    all_objects: &mut *mut GcHeader,
) -> Value {
    let mut current = table_from_entries(&[(key_x, Value::from_i48(42))], alloc, all_objects, 0)
        .expect("base table");
    for _ in 0..hops {
        let meta = table_from_entries(&[(key_index, current)], alloc, all_objects, 0)
            .expect("index metatable");
        let host = table_from_entries(&[], alloc, all_objects, 0).expect("index host");
        table_set_metatable(host, meta).expect("set chain metatable");
        current = host;
    }
    current
}

fn build_newindex_chain(
    hops: usize,
    key_newindex: Value,
    alloc: &mut GcAllocator,
    all_objects: &mut *mut GcHeader,
) -> Value {
    let mut current = table_from_entries(&[], alloc, all_objects, 0).expect("sink table");
    for _ in 0..hops {
        let meta = table_from_entries(&[(key_newindex, current)], alloc, all_objects, 0)
            .expect("newindex metatable");
        let host = table_from_entries(&[], alloc, all_objects, 0).expect("newindex host");
        table_set_metatable(host, meta).expect("set newindex chain metatable");
        current = host;
    }
    current
}

pub fn check_table_metatables() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let key_own = intern_value(&mut pool, &mut alloc, &mut all_objects, b"own");
    let key_inherited = intern_value(&mut pool, &mut alloc, &mut all_objects, b"inherited");
    let key_missing = intern_value(&mut pool, &mut alloc, &mut all_objects, b"missing");
    let key_x = intern_value(&mut pool, &mut alloc, &mut all_objects, b"x");
    let key_index = intern_value(&mut pool, &mut alloc, &mut all_objects, b"__index");
    let key_newindex = intern_value(&mut pool, &mut alloc, &mut all_objects, b"__newindex");
    let key_call = intern_value(&mut pool, &mut alloc, &mut all_objects, b"__call");
    let key_mode = intern_value(&mut pool, &mut alloc, &mut all_objects, b"__mode");
    let mode_k = intern_value(&mut pool, &mut alloc, &mut all_objects, b"k");
    let mode_v = intern_value(&mut pool, &mut alloc, &mut all_objects, b"v");
    let mode_kv = intern_value(&mut pool, &mut alloc, &mut all_objects, b"kv");
    let mode_other = intern_value(&mut pool, &mut alloc, &mut all_objects, b"x");
    let mut table_invoke = |_: Value, _: &[Value]| -> Result<Value, TableError> {
        panic!("unexpected table metamethod invocation")
    };

    let table = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("table");
    let meta = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("metatable");
    assert_eq!(
        table_get_metatable(table).expect("nil metatable"),
        Value::NIL
    );
    table_set_metatable(table, meta).expect("set metatable");
    assert_eq!(table_get_metatable(table).expect("metatable"), meta);
    table_set_metatable(table, Value::NIL).expect("clear metatable");
    assert_eq!(
        table_get_metatable(table).expect("cleared metatable"),
        Value::NIL
    );
    assert_table_error(
        table_set_metatable(table, Value::from_i48(1)),
        "Metatable must be a table or nil",
    );

    let inherited = table_from_entries(
        &[(key_inherited, Value::from_i48(20))],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("inherited table");
    let meta_index = table_from_entries(&[(key_index, inherited)], &mut alloc, &mut all_objects, 0)
        .expect("index metatable");
    let source = table_from_entries(
        &[(key_own, Value::from_i48(10))],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("source table");
    table_set_metatable(source, meta_index).expect("set index metatable");
    assert_eq!(
        table_get(source, key_own, &mut table_invoke).expect("own"),
        Value::from_i48(10)
    );
    assert_eq!(
        table_get(source, key_inherited, &mut table_invoke).expect("inherited"),
        Value::from_i48(20)
    );
    assert_eq!(
        table_get(source, key_missing, &mut table_invoke).expect("missing"),
        Value::NIL
    );

    let sink = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("sink");
    let meta_newindex =
        table_from_entries(&[(key_newindex, sink)], &mut alloc, &mut all_objects, 0)
            .expect("newindex metatable");
    let target = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("target");
    table_set_metatable(target, meta_newindex).expect("set newindex metatable");
    table_set(
        target,
        key_x,
        Value::from_i48(7),
        &mut alloc,
        &mut table_invoke,
    )
    .expect("newindex table fallback");
    assert!(!table_contains(target, key_x).expect("target unchanged"));
    assert_eq!(
        table_get(sink, key_x, &mut table_invoke).expect("sink written"),
        Value::from_i48(7)
    );

    let chain_100 = build_index_chain(100, key_index, key_x, &mut alloc, &mut all_objects);
    assert_eq!(
        table_get(chain_100, key_x, &mut table_invoke).expect("100 hops allowed"),
        Value::from_i48(42)
    );
    let chain_101 = build_index_chain(101, key_index, key_x, &mut alloc, &mut all_objects);
    assert_table_error(
        table_get(chain_101, key_x, &mut table_invoke),
        "Metatable chain too deep",
    );
    let newindex_101 = build_newindex_chain(101, key_newindex, &mut alloc, &mut all_objects);
    assert_table_error(
        table_set(
            newindex_101,
            key_x,
            Value::from_i48(1),
            &mut alloc,
            &mut table_invoke,
        ),
        "Metatable chain too deep",
    );

    for (mode, expected) in [
        (mode_k, TABLE_FLAG_WEAK_K),
        (mode_v, TABLE_FLAG_WEAK_V),
        (mode_kv, TABLE_FLAG_WEAK_K | TABLE_FLAG_WEAK_V),
        (mode_other, 0),
        (Value::from_i48(1), 0),
    ] {
        let mode_meta = table_from_entries(&[(key_mode, mode)], &mut alloc, &mut all_objects, 0)
            .expect("mode metatable");
        let weak_table =
            table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("weak table");
        table_set_metatable(weak_table, mode_meta).expect("set mode metatable");
        // SAFETY: `weak_table` is a live ObjTable allocated above.
        let flags = unsafe { (*weak_table.as_obj().cast::<ObjTable>()).flags };
        assert_eq!(flags & (TABLE_FLAG_WEAK_K | TABLE_FLAG_WEAK_V), expected);
        table_set_metatable(weak_table, Value::NIL).expect("clear mode metatable");
        // SAFETY: `weak_table` is a live ObjTable allocated above.
        let flags = unsafe { (*weak_table.as_obj().cast::<ObjTable>()).flags };
        assert_eq!(flags & (TABLE_FLAG_WEAK_K | TABLE_FLAG_WEAK_V), 0);
    }

    let mut call_fn_header = GcHeader::new(ObjType::Closure, 0);
    let call_fn = function_value(&mut call_fn_header);
    let call_meta = table_from_entries(&[(key_call, call_fn)], &mut alloc, &mut all_objects, 0)
        .expect("call metatable");
    let callable = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("callable");
    table_set_metatable(callable, call_meta).expect("set call metatable");
    let calls = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&calls);
    let mut call_invoke = move |callee: Value, args: &[Value]| -> Result<Value, CallError> {
        log.borrow_mut().push((callee, args.to_vec()));
        Ok(Value::from_i48(55))
    };
    let argument = Value::from_i48(9);
    assert_eq!(
        dispatch_call(callable, &[argument], &mut call_invoke).expect("__call"),
        Value::from_i48(55)
    );
    let recorded = calls.borrow();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].0, call_fn);
    assert_eq!(recorded[0].1, vec![callable, argument]);
    drop(recorded);

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
