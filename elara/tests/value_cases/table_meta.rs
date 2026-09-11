use core::ptr::null_mut;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use elara::gc::GcAllocator;
use elara::value::{
    GcHeader, InternPool, ObjType, TableError, Value, table_contains, table_equal,
    table_from_entries, table_get, table_get_metatable, table_len, table_set, table_set_metatable,
};

use super::table_support::{assert_table_error, cleanup_objects, function_value, intern_value};

pub fn check_table_metatables_and_equality() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let key_a = intern_value(&mut pool, &mut alloc, &mut all_objects, b"a");
    let key_own = intern_value(&mut pool, &mut alloc, &mut all_objects, b"own");
    let key_inherited = intern_value(&mut pool, &mut alloc, &mut all_objects, b"inherited");
    let key_missing = intern_value(&mut pool, &mut alloc, &mut all_objects, b"missing");
    let key_x = intern_value(&mut pool, &mut alloc, &mut all_objects, b"x");
    let key_index = intern_value(&mut pool, &mut alloc, &mut all_objects, b"__index");
    let key_newindex = intern_value(&mut pool, &mut alloc, &mut all_objects, b"__newindex");
    let key_eq = intern_value(&mut pool, &mut alloc, &mut all_objects, b"__eq");

    let calls = Rc::new(RefCell::new(Vec::new()));
    let next_result = Rc::new(Cell::new(Value::NIL));
    let mut invoke = {
        let calls = Rc::clone(&calls);
        let next_result = Rc::clone(&next_result);
        move |callee: Value, args: &[Value]| -> Result<Value, TableError> {
            calls.borrow_mut().push((callee, args.to_vec()));
            Ok(next_result.get())
        }
    };

    let mut index_fn_header = GcHeader::new(ObjType::Closure, 0);
    let index_fn = function_value(&mut index_fn_header);
    let mut newindex_fn_header = GcHeader::new(ObjType::Closure, 0);
    let newindex_fn = function_value(&mut newindex_fn_header);
    let mut eq_fn_header = GcHeader::new(ObjType::Closure, 0);
    let eq_fn = function_value(&mut eq_fn_header);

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
    table_set_metatable(source, meta_index).expect("set metatable");
    assert_eq!(
        table_get_metatable(source).expect("get metatable"),
        meta_index
    );
    assert_eq!(
        table_get_metatable(inherited).expect("no metatable"),
        Value::NIL
    );
    assert_eq!(
        table_get(source, key_own, &mut invoke).expect("own"),
        Value::from_i48(10)
    );
    assert_eq!(
        table_get(source, key_inherited, &mut invoke).expect("inherited"),
        Value::from_i48(20)
    );
    assert_eq!(
        table_get(source, key_missing, &mut invoke).expect("missing"),
        Value::NIL
    );

    let meta_index_fn =
        table_from_entries(&[(key_index, index_fn)], &mut alloc, &mut all_objects, 0)
            .expect("function index metatable");
    let source_fn = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("empty source");
    table_set_metatable(source_fn, meta_index_fn).expect("set function index meta");
    next_result.set(Value::from_i48(77));
    assert_eq!(
        table_get(source_fn, key_missing, &mut invoke).expect("function index"),
        Value::from_i48(77)
    );
    let recorded = calls.borrow().last().expect("index call").clone();
    assert_eq!(recorded.0, index_fn);
    assert_eq!(recorded.1, vec![source_fn, key_missing]);

    let meta_bad_index = table_from_entries(
        &[(key_index, Value::from_i48(1))],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("bad index metatable");
    let bad_source = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("bad source");
    table_set_metatable(bad_source, meta_bad_index).expect("set bad index meta");
    assert_table_error(
        table_get(bad_source, key_x, &mut invoke),
        "__index must be a table or function",
    );

    let sink = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("sink table");
    let meta_newindex =
        table_from_entries(&[(key_newindex, sink)], &mut alloc, &mut all_objects, 0)
            .expect("newindex metatable");
    let target = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("target");
    table_set_metatable(target, meta_newindex).expect("set newindex meta");
    table_set(target, key_x, Value::from_i48(5), &mut alloc, &mut invoke).expect("newindex table");
    assert!(!table_contains(target, key_x).expect("target unchanged"));
    assert_eq!(
        table_get(sink, key_x, &mut invoke).expect("sink written"),
        Value::from_i48(5)
    );
    assert_eq!(table_len(sink).expect("sink len"), Value::from_i48(1));

    let meta_newindex_fn = table_from_entries(
        &[(key_newindex, newindex_fn)],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("function newindex metatable");
    let target_fn = table_from_entries(
        &[(key_own, Value::from_i48(1))],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("function target");
    table_set_metatable(target_fn, meta_newindex_fn).expect("set function newindex meta");
    let call_count = calls.borrow().len();
    table_set(
        target_fn,
        key_own,
        Value::from_i48(9),
        &mut alloc,
        &mut invoke,
    )
    .expect("present key bypass");
    assert_eq!(
        table_get(target_fn, key_own, &mut invoke).expect("updated"),
        Value::from_i48(9)
    );
    assert_eq!(calls.borrow().len(), call_count);
    next_result.set(Value::NIL);
    table_set(
        target_fn,
        key_x,
        Value::from_i48(6),
        &mut alloc,
        &mut invoke,
    )
    .expect("newindex function");
    assert!(!table_contains(target_fn, key_x).expect("target fn unchanged"));
    let recorded = calls.borrow().last().expect("newindex call").clone();
    assert_eq!(recorded.0, newindex_fn);
    assert_eq!(recorded.1, vec![target_fn, key_x, Value::from_i48(6)]);

    let left = table_from_entries(
        &[(key_a, Value::from_i48(1))],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("left table");
    let right = table_from_entries(
        &[(key_a, Value::from_i48(1))],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("right table");
    assert!(!table_equal(left, right, &mut invoke).expect("identity equality unequal"));
    assert!(table_equal(left, left, &mut invoke).expect("identity equality equal"));
    let meta_eq = table_from_entries(&[(key_eq, eq_fn)], &mut alloc, &mut all_objects, 0)
        .expect("eq metatable");
    table_set_metatable(left, meta_eq).expect("set eq meta");
    next_result.set(Value::TRUE);
    assert!(table_equal(left, right, &mut invoke).expect("eq true"));
    let recorded = calls.borrow().last().expect("eq call").clone();
    assert_eq!(recorded.0, eq_fn);
    assert_eq!(recorded.1, vec![left, right]);
    next_result.set(Value::FALSE);
    assert!(!table_equal(left, right, &mut invoke).expect("eq false"));
    let call_count = calls.borrow().len();
    assert!(!table_equal(left, Value::from_i48(1), &mut invoke).expect("table vs int"));
    assert_eq!(calls.borrow().len(), call_count);

    assert_table_error(
        table_set_metatable(right, Value::from_i48(1)),
        "Metatable must be a table or nil",
    );
    assert_table_error(
        table_len(Value::from_i48(1)),
        "Attempt to get length of int",
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
