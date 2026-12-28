mod common;

use core::mem::size_of;
use core::ptr::{NonNull, null_mut};

use common::parse_ok;
use elara::compiler::{
    MatchAllocator, collect_variadic_rest, compile_module, construct_array, construct_tuple,
    expand_spread_values,
};
use elara::gc::GcAllocator;
use elara::parser::parse_module;
use elara::status::ElaraStatus;
use elara::value::{GcHeader, ObjArray, ObjTuple, ObjType, Value};

fn array_values(value: Value) -> Vec<Value> {
    // SAFETY: The test only calls this on values known to be arrays.
    let array = unsafe { &*value.as_obj().cast::<ObjArray>() };
    if array.data.is_null() || array.len == 0 {
        return Vec::new();
    }
    // SAFETY: `data` owns `len` initialized Value slots.
    unsafe { core::slice::from_raw_parts(array.data, array.len as usize).to_vec() }
}

#[test]
fn variadic_rest_collects_extra_args_and_spread_expands_arrays_in_calls_and_literals() {
    let compiled = compile_module(&parse_ok(
        "fn sum(base: int, ...rest: array) -> int { return base }\n\
fn untyped_rest(base: int, ...rest) -> int { return base }\n\
fn spread_target(x: int) -> int { return x }\n\
var arr = [1, 2]\n\
let result = spread_target(...arr)\n\
let literal = [0, ...arr, 3]\n",
    ))
    .expect("variadics and spread compile");
    let sum = compiled.function("sum").expect("sum");
    assert!(sum.variadic);
    assert_eq!(sum.fixed_params, 1);
    let untyped = compiled.function("untyped_rest").expect("untyped rest");
    assert!(untyped.variadic);
    assert_eq!(untyped.fixed_params, 1);
    assert!(
        compiled
            .calls
            .iter()
            .any(|call| call.arguments.iter().any(|arg| arg.spread))
    );

    let parse_error = parse_module("fn bad(...) {}\n").expect_err("unnamed variadic");
    assert_eq!(parse_error.status, ElaraStatus::ErrSyntax);
    assert_eq!(parse_error.message, "Variadic parameter requires a name");
    let compile_error = compile_module(&parse_ok("fn bad(...rest: int) {}\n"))
        .expect_err("non-array variadic annotation");
    assert_eq!(compile_error.status, ElaraStatus::ErrType);
    assert_eq!(
        compile_error.message,
        "Variadic parameter must be annotated as array"
    );

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut allocator = MatchAllocator {
        alloc: &mut alloc,
        all_objects: &mut all_objects,
        gc_color: 0,
    };

    let mut data_one = [Value::from_i48(1), Value::from_i48(2)];
    let mut array_one = ObjArray {
        header: GcHeader::new(ObjType::Array, 0),
        data: data_one.as_mut_ptr(),
        len: 2,
        capacity: 2,
        version: 0,
        reserved: 0,
    };
    let array_one_value = Value::from_obj(
        NonNull::new(&raw mut array_one.header).expect("non-null"),
        ObjType::Array,
    );
    let mut data_two = [Value::from_i48(3), Value::from_i48(4)];
    let mut array_two = ObjArray {
        header: GcHeader::new(ObjType::Array, 0),
        data: data_two.as_mut_ptr(),
        len: 2,
        capacity: 2,
        version: 0,
        reserved: 0,
    };
    let array_two_value = Value::from_obj(
        NonNull::new(&raw mut array_two.header).expect("non-null"),
        ObjType::Array,
    );

    let rest = collect_variadic_rest(
        &[
            Value::from_i48(10),
            Value::from_i48(20),
            Value::from_i48(30),
        ],
        1,
        &mut allocator,
    )
    .expect("rest array");
    assert_eq!(
        array_values(rest),
        vec![Value::from_i48(20), Value::from_i48(30)]
    );
    let empty_rest =
        collect_variadic_rest(&[Value::from_i48(10)], 1, &mut allocator).expect("empty rest");
    assert!(array_values(empty_rest).is_empty());
    let error = collect_variadic_rest(&[], 1, &mut allocator).expect_err("missing fixed arg");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(
        error.message,
        "Wrong number of arguments: expected at least 1, got 0"
    );

    assert_eq!(
        expand_spread_values(&[(array_one_value, true), (Value::from_i48(5), false)])
            .expect("call spread"),
        vec![Value::from_i48(1), Value::from_i48(2), Value::from_i48(5)]
    );
    assert_eq!(
        expand_spread_values(&[
            (Value::from_i48(0), false),
            (array_one_value, true),
            (Value::from_i48(5), false),
            (array_two_value, true),
        ])
        .expect("multiple spreads"),
        vec![
            Value::from_i48(0),
            Value::from_i48(1),
            Value::from_i48(2),
            Value::from_i48(5),
            Value::from_i48(3),
            Value::from_i48(4),
        ]
    );
    let error = expand_spread_values(&[(Value::from_i48(1), true)]).expect_err("spread int");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "Spread value must be an array");
    let tuple_value = construct_tuple(&[Value::from_i48(1)], &mut allocator).expect("tuple");
    let error = expand_spread_values(&[(tuple_value, true)]).expect_err("spread tuple");
    assert_eq!(error.message, "Spread value must be an array");

    let literal = construct_array(
        &[
            (Value::from_i48(0), false),
            (array_one_value, true),
            (Value::from_i48(5), false),
        ],
        &mut allocator,
    )
    .expect("array literal spread");
    assert_eq!(
        array_values(literal),
        vec![
            Value::from_i48(0),
            Value::from_i48(1),
            Value::from_i48(2),
            Value::from_i48(5),
        ]
    );
    let both = construct_array(
        &[(array_one_value, true), (array_two_value, true)],
        &mut allocator,
    )
    .expect("multiple spreads literal");
    assert_eq!(
        array_values(both),
        vec![
            Value::from_i48(1),
            Value::from_i48(2),
            Value::from_i48(3),
            Value::from_i48(4),
        ]
    );

    // SAFETY: Every object on `all_objects` was allocated through `alloc` by
    // array or tuple constructors.
    unsafe {
        let mut current = all_objects;
        while !current.is_null() {
            let next = (*current).next;
            match (*current).obj_type {
                ObjType::Array => {
                    let array = current.cast::<ObjArray>();
                    if !(*array).data.is_null() {
                        alloc.free_bytes(
                            (*array).data.cast::<u8>(),
                            (*array).capacity as usize * size_of::<Value>(),
                        );
                    }
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjArray>());
                }
                ObjType::Tuple => {
                    let tuple = current.cast::<ObjTuple>();
                    alloc.free_bytes(
                        current.cast::<u8>(),
                        ObjTuple::alloc_size((*tuple).len as usize),
                    );
                }
                _ => {}
            }
            current = next;
        }
    }
    assert_eq!(alloc.bytes_allocated, 0);
}
