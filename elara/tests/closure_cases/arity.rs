use crate::common::*;

use elara::compiler::{
    check_arity, check_call_arguments, check_parameters, check_return_value, compile_module,
};
use elara::types::resolve_module;
use elara::value::Value;

pub fn strict_arity_and_parameter_return_checks() {
    let arity_module = parse_ok(
        "fn fixed(a: int, b: int) -> int { return a + b }\n\
fn variadic(a: int, ...rest) -> int { return a }\n\
fn opt(value: int?) -> int? = nil\n\
fn untyped(a, b) = a\n",
    );
    let types = resolve_module(&arity_module).expect("types resolve");
    let arity_compiled = compile_module(&arity_module).expect("arity functions compile");
    let fixed_compiled = arity_compiled.function("fixed").expect("fixed compiled");
    assert_eq!(fixed_compiled.fixed_params, 2);
    assert!(!fixed_compiled.variadic);
    let variadic_compiled = arity_compiled
        .function("variadic")
        .expect("variadic compiled");
    assert_eq!(variadic_compiled.fixed_params, 1);
    assert!(variadic_compiled.variadic);

    let fixed = find_fn(&arity_module, "fixed");
    let variadic = find_fn(&arity_module, "variadic");
    let opt = find_fn(&arity_module, "opt");
    let untyped = find_fn(&arity_module, "untyped");

    assert!(check_arity(2, false, 2).is_ok());
    assert_eq!(
        check_arity(2, false, 1).unwrap_err().message,
        "Wrong number of arguments: expected 2, got 1"
    );
    assert_eq!(
        check_arity(2, false, 3).unwrap_err().message,
        "Wrong number of arguments: expected 2, got 3"
    );
    assert!(check_arity(1, true, 1).is_ok());
    assert!(check_arity(1, true, 4).is_ok());
    assert_eq!(
        check_arity(1, true, 0).unwrap_err().message,
        "Wrong number of arguments: expected at least 1, got 0"
    );

    assert!(
        check_call_arguments(
            &fixed.params,
            &[Value::from_i48(1), Value::from_i48(2)],
            &types
        )
        .is_ok()
    );
    assert_eq!(
        check_call_arguments(&fixed.params, &[Value::from_i48(1)], &types)
            .unwrap_err()
            .message,
        "Wrong number of arguments: expected 2, got 1"
    );
    assert_eq!(
        check_call_arguments(
            &fixed.params,
            &[Value::from_i48(1), Value::from_f64(2.0)],
            &types,
        )
        .unwrap_err()
        .message,
        "Type mismatch: expected int, got float"
    );
    assert!(
        check_parameters(
            &fixed.params,
            &[Value::from_i48(1), Value::from_i48(2)],
            &types
        )
        .is_ok()
    );
    assert_eq!(
        check_parameters(
            &fixed.params,
            &[Value::from_i48(1), Value::from_f64(2.0)],
            &types,
        )
        .unwrap_err()
        .message,
        "Type mismatch: expected int, got float"
    );
    assert!(check_call_arguments(&opt.params, &[Value::NIL], &types).is_ok());
    assert!(check_call_arguments(&opt.params, &[Value::from_i48(1)], &types).is_ok());
    assert_eq!(
        check_call_arguments(&opt.params, &[Value::TRUE], &types)
            .unwrap_err()
            .message,
        "Type mismatch: expected int?, got bool"
    );
    assert!(
        check_call_arguments(
            &variadic.params,
            &[
                Value::from_i48(1),
                Value::from_f64(2.0),
                Value::from_bool(true)
            ],
            &types
        )
        .is_ok()
    );
    assert_eq!(
        check_call_arguments(&variadic.params, &[], &types)
            .unwrap_err()
            .message,
        "Wrong number of arguments: expected at least 1, got 0"
    );
    assert!(
        check_call_arguments(
            &untyped.params,
            &[Value::from_f64(1.0), Value::TRUE],
            &types,
        )
        .is_ok()
    );

    assert!(check_return_value(fixed.return_type.as_ref(), Value::from_i48(3), &types).is_ok());
    assert_eq!(
        check_return_value(fixed.return_type.as_ref(), Value::from_f64(3.0), &types)
            .unwrap_err()
            .message,
        "Type mismatch: expected int, got float"
    );
    assert!(check_return_value(opt.return_type.as_ref(), Value::NIL, &types).is_ok());
    assert!(check_return_value(opt.return_type.as_ref(), Value::from_i48(3), &types).is_ok());
    assert_eq!(
        check_return_value(opt.return_type.as_ref(), Value::TRUE, &types)
            .unwrap_err()
            .message,
        "Type mismatch: expected int?, got bool"
    );
    assert!(check_return_value(untyped.return_type.as_ref(), Value::TRUE, &types).is_ok());
}
