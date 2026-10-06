use core::ptr::{NonNull, null_mut};

use elara::compiler::{ARRAY_METHODS, ResolvedMethod, resolve_method};
use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::stdlib::{ArrayContext, ArrayError, ArrayModule};
use elara::value::{GcHeader, InternPool, ObjArray, ObjType, Value};
use elara::vm::RaisedError;

use super::support::{cleanup_objects, intern_value, string_bytes};

fn assert_error<T: core::fmt::Debug>(result: Result<T, ArrayError>, message: &str) {
    let error = result.expect_err("expected array error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

fn assert_same_error<T: core::fmt::Debug, U: core::fmt::Debug>(
    direct: Result<T, ArrayError>,
    method: Result<U, ArrayError>,
    message: &str,
) {
    assert_error(direct, message);
    assert_error(method, message);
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

fn resolved_array_name(receiver: Value, method: &str) -> String {
    match resolve_method(receiver, method).expect("array method resolves") {
        ResolvedMethod::ArrayIntrinsic { name } => {
            assert_eq!(name, method);
            name
        }
        other => panic!("expected array intrinsic, got {other:?}"),
    }
}

pub fn array_method_sugar_matches_module_functions_and_errors() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let comma = intern_value(&mut pool, &mut alloc, &mut all_objects, b",");
    let module = ArrayModule::new();
    let i = Value::from_i48;

    let mut desc_header = GcHeader::new(ObjType::NativeFn, 0);
    let desc_fn = Value::from_obj(
        NonNull::new(&raw mut desc_header).expect("non-null"),
        ObjType::NativeFn,
    );
    let mut context = ArrayContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let mut invoke = |callee: Value, args: &[Value]| -> Result<Value, RaisedError> {
        assert_eq!(callee.as_obj() as usize, desc_fn.as_obj() as usize);
        let left = args[0].to_i64().expect("left int");
        let right = args[1].to_i64().expect("right int");
        Ok(Value::from_bool(left > right))
    };

    let resolver_array = module.create(&mut context, &[]).expect("resolver array");
    for method in ARRAY_METHODS {
        assert_eq!(
            resolve_method(resolver_array, method).expect("array method"),
            ResolvedMethod::ArrayIntrinsic {
                name: (*method).to_string()
            }
        );
    }

    let direct = module.create(&mut context, &[]).expect("direct array");
    let sugar = module.create(&mut context, &[]).expect("sugar array");
    assert_eq!(
        module
            .push(&mut context, &[direct, i(4)])
            .expect("module push"),
        module
            .call_method(
                &resolved_array_name(sugar, "push"),
                &mut context,
                sugar,
                &[i(4)],
                &mut invoke,
            )
            .expect("method push")
    );
    assert_eq!(snapshot(direct), snapshot(sugar));
    assert_eq!(version(direct), version(sugar));
    assert_eq!(
        module.pop(&[direct]).expect("module pop"),
        module
            .call_method("pop", &mut context, sugar, &[], &mut invoke)
            .expect("method pop")
    );
    assert_eq!(snapshot(direct), snapshot(sugar));
    assert_eq!(version(direct), version(sugar));
    assert_same_error(
        module.push(&mut context, &[direct]),
        module.call_method("push", &mut context, sugar, &[], &mut invoke),
        "array.push expects 2 arguments",
    );
    assert_same_error(
        module.pop(&[direct, i(0)]),
        module.call_method("pop", &mut context, sugar, &[i(0)], &mut invoke),
        "array.pop expects 1 argument",
    );
    assert_error(
        module.call_method("push", &mut context, Value::NIL, &[i(1)], &mut invoke),
        "array.push expects an array",
    );

    let direct = module.create(&mut context, &[]).expect("direct array");
    let sugar = module.create(&mut context, &[]).expect("sugar array");
    assert_eq!(
        module
            .insert(&mut context, &[direct, i(0), i(1)])
            .expect("module insert"),
        module
            .call_method(
                &resolved_array_name(sugar, "insert"),
                &mut context,
                sugar,
                &[i(0), i(1)],
                &mut invoke,
            )
            .expect("method insert")
    );
    assert_eq!(snapshot(direct), snapshot(sugar));
    assert_eq!(
        module.remove(&[direct, i(0)]).expect("module remove"),
        module
            .call_method(
                &resolved_array_name(sugar, "remove"),
                &mut context,
                sugar,
                &[i(0)],
                &mut invoke,
            )
            .expect("method remove")
    );
    assert_eq!(snapshot(direct), snapshot(sugar));
    assert_eq!(version(direct), version(sugar));
    assert_same_error(
        module.remove(&[direct, i(0)]),
        module.call_method("remove", &mut context, sugar, &[i(0)], &mut invoke),
        "Array index out of bounds",
    );
    assert_same_error(
        module.insert(&mut context, &[direct, Value::from_f64(0.0), i(1)]),
        module.call_method(
            "insert",
            &mut context,
            sugar,
            &[Value::from_f64(0.0), i(1)],
            &mut invoke,
        ),
        "Array index must be an int, got float",
    );
    assert_same_error(
        module.insert(&mut context, &[direct, i(0)]),
        module.call_method("insert", &mut context, sugar, &[i(0)], &mut invoke),
        "array.insert expects 3 arguments",
    );

    let direct = array_of(&module, &mut context, &[i(1), i(2), i(3)]);
    let sugar = array_of(&module, &mut context, &[i(1), i(2), i(3)]);
    let direct_slice = module
        .slice(&mut context, &[direct, i(1)])
        .expect("module slice");
    let method_slice = module
        .call_method("slice", &mut context, sugar, &[i(1)], &mut invoke)
        .expect("method slice");
    expect_ints(direct_slice, &[2, 3]);
    assert_eq!(snapshot(direct_slice), snapshot(method_slice));
    let direct_copy = module.copy(&mut context, &[direct]).expect("module copy");
    let method_copy = module
        .call_method("copy", &mut context, sugar, &[], &mut invoke)
        .expect("method copy");
    assert_eq!(snapshot(direct_copy), snapshot(method_copy));
    assert_ne!(direct_copy.as_obj() as usize, direct.as_obj() as usize);
    assert_ne!(method_copy.as_obj() as usize, sugar.as_obj() as usize);
    assert_same_error(
        module.slice(&mut context, &[direct]),
        module.call_method("slice", &mut context, sugar, &[], &mut invoke),
        "array.slice expects 2 or 3 arguments",
    );

    assert_eq!(
        module.contains(&[direct, i(2)]).expect("module contains"),
        module
            .call_method("contains", &mut context, sugar, &[i(2)], &mut invoke)
            .expect("method contains")
    );
    assert_same_error(
        module.contains(&[direct]),
        module.call_method("contains", &mut context, sugar, &[], &mut invoke),
        "array.contains expects 2 arguments",
    );
    let direct_joined = module
        .join(&mut context, &[direct, comma], &mut invoke)
        .expect("module join");
    let method_joined = module
        .call_method("join", &mut context, sugar, &[comma], &mut invoke)
        .expect("method join");
    assert_eq!(string_bytes(direct_joined), string_bytes(method_joined));
    assert_same_error(
        module.join(&mut context, &[direct, i(0)], &mut invoke),
        module.call_method("join", &mut context, sugar, &[i(0)], &mut invoke),
        "array.join expects a string separator",
    );

    let direct = array_of(&module, &mut context, &[i(1), i(2), i(3)]);
    let sugar = array_of(&module, &mut context, &[i(1), i(2), i(3)]);
    let reversed = module.reverse(&[direct]).expect("module reverse");
    assert_eq!(reversed.as_obj() as usize, direct.as_obj() as usize);
    let method_reversed = module
        .call_method("reverse", &mut context, sugar, &[], &mut invoke)
        .expect("method reverse");
    assert_eq!(method_reversed.as_obj() as usize, sugar.as_obj() as usize);
    expect_ints(direct, &[3, 2, 1]);
    assert_eq!(snapshot(direct), snapshot(sugar));
    assert_eq!(version(direct), version(sugar));
    assert_same_error(
        module.reverse(&[direct, sugar]),
        module.call_method("reverse", &mut context, sugar, &[direct], &mut invoke),
        "array.reverse expects 1 argument",
    );

    let direct = array_of(&module, &mut context, &[i(1), i(3), i(2)]);
    let sugar = array_of(&module, &mut context, &[i(1), i(3), i(2)]);
    let sorted = module
        .sort(&mut context, &[direct, desc_fn], &mut invoke)
        .expect("module sort");
    assert_eq!(sorted.as_obj() as usize, direct.as_obj() as usize);
    let method_sorted = module
        .call_method("sort", &mut context, sugar, &[desc_fn], &mut invoke)
        .expect("method sort");
    assert_eq!(method_sorted.as_obj() as usize, sugar.as_obj() as usize);
    expect_ints(direct, &[3, 2, 1]);
    assert_eq!(snapshot(direct), snapshot(sugar));
    assert_eq!(version(direct), version(sugar));
    assert_same_error(
        module.sort(&mut context, &[direct, Value::NIL], &mut invoke),
        module.call_method("sort", &mut context, sugar, &[Value::NIL], &mut invoke),
        "array.sort expects a function comparator",
    );

    let direct = array_of(&module, &mut context, &[i(1), i(2)]);
    let sugar = array_of(&module, &mut context, &[i(1), i(2)]);
    assert_eq!(
        module.clear(&[direct]).expect("module clear"),
        module
            .call_method("clear", &mut context, sugar, &[], &mut invoke)
            .expect("method clear")
    );
    assert_eq!(snapshot(direct), snapshot(sugar));
    assert_eq!(version(direct), version(sugar));
    assert_same_error(
        module.clear(&[direct, sugar]),
        module.call_method("clear", &mut context, sugar, &[direct], &mut invoke),
        "array.clear expects 1 argument",
    );

    let direct = array_of(&module, &mut context, &[i(1)]);
    let sugar = array_of(&module, &mut context, &[i(1)]);
    let addition = array_of(&module, &mut context, &[i(2)]);
    let direct_concat = module
        .concat(&mut context, &[direct, addition])
        .expect("module concat");
    let method_concat = module
        .call_method("concat", &mut context, sugar, &[addition], &mut invoke)
        .expect("method concat");
    expect_ints(direct_concat, &[1, 2]);
    assert_eq!(snapshot(direct_concat), snapshot(method_concat));
    assert_same_error(
        module.concat(&mut context, &[direct, Value::NIL]),
        module.call_method("concat", &mut context, sugar, &[Value::NIL], &mut invoke),
        "array.concat expects an array",
    );
    assert_same_error(
        module.concat(&mut context, &[direct]),
        module.call_method("concat", &mut context, sugar, &[], &mut invoke),
        "array.concat expects 2 arguments",
    );

    let unknown = module
        .call_method("missing", &mut context, direct, &[], &mut invoke)
        .expect_err("unknown method");
    assert_eq!(unknown.status, ElaraStatus::ErrRuntime);
    assert_eq!(unknown.message, "Attempt to call method 'missing' on array");

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
