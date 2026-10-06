use core::ptr::{NonNull, null_mut};

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::stdlib::{ArrayContext, ArrayError, ArrayModule};
use elara::value::{
    GcHeader, InternPool, ObjArray, ObjType, Value, array_get, table_from_entries,
    table_set_metatable,
};
use elara::vm::RaisedError;

use super::support::{cleanup_objects, intern_value, string_bytes};

fn assert_error<T: core::fmt::Debug>(result: Result<T, ArrayError>, message: &str) {
    let error = result.expect_err("expected array error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

fn snapshot(value: Value) -> Vec<Value> {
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

fn expect_ints(value: Value, expected: &[i64]) {
    let expected: Vec<Value> = expected.iter().map(|n| Value::from_i48(*n)).collect();
    assert_eq!(snapshot(value), expected);
}

fn version(value: Value) -> u32 {
    // SAFETY: Caller passes a live ObjArray.
    unsafe { (*value.as_obj().cast::<ObjArray>()).version }
}

fn array_of(module: &ArrayModule, context: &mut ArrayContext<'_>, values: &[Value]) -> Value {
    let array = module.create(context, &[]).expect("array");
    for value in values {
        module.push(context, &[array, *value]).expect("push");
    }
    array
}

pub fn array_sort_is_stable_supports_comparators_and_returns_receiver() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let module = ArrayModule::new();
    let i = Value::from_i48;

    let x = intern_value(&mut pool, &mut alloc, &mut all_objects, b"x");
    let comma = intern_value(&mut pool, &mut alloc, &mut all_objects, b",");
    let custom_result = intern_value(&mut pool, &mut alloc, &mut all_objects, b"custom");
    let a = intern_value(&mut pool, &mut alloc, &mut all_objects, b"a");
    let b = intern_value(&mut pool, &mut alloc, &mut all_objects, b"b");
    let c = intern_value(&mut pool, &mut alloc, &mut all_objects, b"c");
    let call_key = intern_value(&mut pool, &mut alloc, &mut all_objects, b"__call");
    let tostring_key = intern_value(&mut pool, &mut alloc, &mut all_objects, b"__tostring");

    let mut desc_header = GcHeader::new(ObjType::NativeFn, 0);
    let desc_fn = Value::from_obj(
        NonNull::new(&raw mut desc_header).expect("non-null"),
        ObjType::NativeFn,
    );
    let mut key_header = GcHeader::new(ObjType::NativeFn, 0);
    let key_fn = Value::from_obj(
        NonNull::new(&raw mut key_header).expect("non-null"),
        ObjType::NativeFn,
    );
    let mut fail_header = GcHeader::new(ObjType::NativeFn, 0);
    let fail_fn = Value::from_obj(
        NonNull::new(&raw mut fail_header).expect("non-null"),
        ObjType::NativeFn,
    );
    let mut tostring_header = GcHeader::new(ObjType::NativeFn, 0);
    let tostring_fn = Value::from_obj(
        NonNull::new(&raw mut tostring_header).expect("non-null"),
        ObjType::NativeFn,
    );
    let tostring_meta = table_from_entries(
        &[(tostring_key, tostring_fn)],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("tostring metatable");
    let custom_table =
        table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("custom table");
    table_set_metatable(custom_table, tostring_meta).expect("set metatable");
    let callable_meta = table_from_entries(&[(call_key, desc_fn)], &mut alloc, &mut all_objects, 0)
        .expect("callable metatable");
    let callable_table =
        table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("callable table");
    table_set_metatable(callable_table, callable_meta).expect("set callable metatable");
    let non_callable =
        table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("non-callable table");
    let mut context = ArrayContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let mut invoke = |callee: Value, args: &[Value]| -> Result<Value, RaisedError> {
        let id = callee.as_obj() as usize;
        if id == desc_fn.as_obj() as usize {
            let offset = usize::from(args[0].is_obj_type(ObjType::Table));
            let left = args[offset].to_i64().expect("left int");
            let right = args[offset + 1].to_i64().expect("right int");
            return Ok(Value::from_bool(left > right));
        }
        if id == key_fn.as_obj() as usize {
            let left = array_get(args[0], i(0)).expect("left key");
            let right = array_get(args[1], i(0)).expect("right key");
            return Ok(Value::from_bool(left.to_i64() < right.to_i64()));
        }
        if id == fail_fn.as_obj() as usize {
            return Err(RaisedError::runtime("comparator failed", Value::NIL));
        }
        if id == tostring_fn.as_obj() as usize {
            return Ok(custom_result);
        }
        panic!("unexpected callback callee");
    };

    let numbers = array_of(&module, &mut context, &[i(1), i(2), i(3)]);
    assert_eq!(
        module.contains(&[numbers, i(2)]).expect("contains"),
        Value::TRUE
    );
    assert_eq!(
        module.contains(&[numbers, i(9)]).expect("contains"),
        Value::FALSE
    );
    assert_eq!(
        module
            .contains(&[numbers, Value::from_f64(1.0)])
            .expect("contains numeric equality"),
        Value::TRUE
    );
    assert_error(
        module.contains(&[numbers]),
        "array.contains expects 2 arguments",
    );
    assert_error(
        module.contains(&[numbers, i(1), i(2)]),
        "array.contains expects 2 arguments",
    );
    assert_error(
        module.contains(&[Value::NIL, i(1)]),
        "array.contains expects an array",
    );

    let mixed = array_of(
        &module,
        &mut context,
        &[i(1), Value::TRUE, Value::NIL, x, Value::from_f64(2.5)],
    );
    let joined = module
        .join(&mut context, &[mixed], &mut invoke)
        .expect("join default");
    assert_eq!(string_bytes(joined), b"1truenilx2.5");
    let joined_sep = module
        .join(&mut context, &[mixed, comma], &mut invoke)
        .expect("join separator");
    assert_eq!(string_bytes(joined_sep), b"1,true,nil,x,2.5");
    let empty_array = module.create(&mut context, &[]).expect("empty array");
    let joined_empty = module
        .join(&mut context, &[empty_array], &mut invoke)
        .expect("join empty");
    assert_eq!(string_bytes(joined_empty), b"");

    let custom_array = array_of(&module, &mut context, &[custom_table, x]);
    let joined_custom = module
        .join(&mut context, &[custom_array, comma], &mut invoke)
        .expect("join custom tostring");
    assert_eq!(string_bytes(joined_custom), b"custom,x");

    assert_error(
        module.join(&mut context, &[mixed, i(0)], &mut invoke),
        "array.join expects a string separator",
    );
    assert_error(
        module.join(&mut context, &[mixed, Value::NIL], &mut invoke),
        "array.join expects a string separator",
    );
    assert_error(
        module.join(&mut context, &[Value::NIL], &mut invoke),
        "array.join expects an array",
    );
    assert_error(
        module.join(&mut context, &[], &mut invoke),
        "array.join expects 1 or 2 arguments",
    );
    assert_error(
        module.join(&mut context, &[mixed, comma, x], &mut invoke),
        "array.join expects 1 or 2 arguments",
    );

    let reversible = array_of(&module, &mut context, &[i(1), i(2), i(3)]);
    let before_reverse = version(reversible);
    let reversed = module.reverse(&[reversible]).expect("reverse");
    assert_eq!(reversed.as_obj() as usize, reversible.as_obj() as usize);
    expect_ints(reversible, &[3, 2, 1]);
    assert_eq!(version(reversible), before_reverse + 1);
    let reverse_empty = module.create(&mut context, &[]).expect("reverse empty");
    module.reverse(&[reverse_empty]).expect("reverse empty");
    assert_eq!(version(reverse_empty), 1);
    assert_error(module.reverse(&[]), "array.reverse expects 1 argument");
    assert_error(
        module.reverse(&[reversible, reversible]),
        "array.reverse expects 1 argument",
    );
    assert_error(
        module.reverse(&[Value::NIL]),
        "array.reverse expects an array",
    );

    let sortable = array_of(&module, &mut context, &[i(3), i(1), i(2), i(1)]);
    let before_sort = version(sortable);
    let sorted = module
        .sort(&mut context, &[sortable], &mut invoke)
        .expect("default sort");
    assert_eq!(sorted.as_obj() as usize, sortable.as_obj() as usize);
    expect_ints(sortable, &[1, 1, 2, 3]);
    assert_eq!(version(sortable), before_sort + 1);

    let strings = array_of(&module, &mut context, &[b, a, c]);
    module
        .sort(&mut context, &[strings], &mut invoke)
        .expect("string sort");
    assert_eq!(snapshot(strings), vec![a, b, c]);

    let incomparable = array_of(&module, &mut context, &[a, i(1)]);
    let before_incomparable = version(incomparable);
    assert_error(
        module.sort(&mut context, &[incomparable], &mut invoke),
        "Attempt to compare int and string",
    );
    assert_eq!(snapshot(incomparable), vec![a, i(1)]);
    assert_eq!(version(incomparable), before_incomparable);

    let descending = array_of(&module, &mut context, &[i(1), i(3), i(2), i(3)]);
    let before_desc = version(descending);
    let result = module
        .sort(&mut context, &[descending, desc_fn], &mut invoke)
        .expect("comparator sort");
    assert_eq!(result.as_obj() as usize, descending.as_obj() as usize);
    expect_ints(descending, &[3, 3, 2, 1]);
    assert_eq!(version(descending), before_desc + 1);

    let callable_sorted = array_of(&module, &mut context, &[i(1), i(3), i(2)]);
    module
        .sort(
            &mut context,
            &[callable_sorted, callable_table],
            &mut invoke,
        )
        .expect("callable table comparator");
    expect_ints(callable_sorted, &[3, 2, 1]);

    let first = array_of(&module, &mut context, &[i(2), i(0)]);
    let second = array_of(&module, &mut context, &[i(1), i(1)]);
    let third = array_of(&module, &mut context, &[i(2), i(2)]);
    let fourth = array_of(&module, &mut context, &[i(1), i(3)]);
    let stable = array_of(&module, &mut context, &[first, second, third, fourth]);
    module
        .sort(&mut context, &[stable, key_fn], &mut invoke)
        .expect("stable sort");
    let ordered = snapshot(stable);
    let keys: Vec<i64> = ordered
        .iter()
        .map(|pair| {
            array_get(*pair, i(0))
                .expect("key")
                .to_i64()
                .expect("key int")
        })
        .collect();
    let ids: Vec<i64> = ordered
        .iter()
        .map(|pair| {
            array_get(*pair, i(1))
                .expect("id")
                .to_i64()
                .expect("id int")
        })
        .collect();
    assert_eq!(keys, vec![1, 1, 2, 2]);
    assert_eq!(ids, vec![1, 3, 0, 2]);

    let failing = array_of(&module, &mut context, &[i(3), i(1), i(2)]);
    let before_failure = version(failing);
    assert_error(
        module.sort(&mut context, &[failing, fail_fn], &mut invoke),
        "comparator failed",
    );
    expect_ints(failing, &[3, 1, 2]);
    assert_eq!(version(failing), before_failure);

    for comparator in [Value::NIL, i(1), non_callable] {
        assert_error(
            module.sort(&mut context, &[sortable, comparator], &mut invoke),
            "array.sort expects a function comparator",
        );
    }
    assert_error(
        module.sort(&mut context, &[Value::NIL], &mut invoke),
        "array.sort expects an array",
    );
    assert_error(
        module.sort(&mut context, &[], &mut invoke),
        "array.sort expects 1 or 2 arguments",
    );
    assert_error(
        module.sort(&mut context, &[sortable, desc_fn, key_fn], &mut invoke),
        "array.sort expects 1 or 2 arguments",
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
