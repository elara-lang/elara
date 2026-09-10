use crate::common::*;

use std::cell::Cell;
use std::rc::Rc;

use elara::compiler::{MatchArm, bind_destructuring_with_types, compile_module, evaluate_match};
use elara::status::ElaraStatus;
use elara::types::resolve_module;
use elara::value::Value;

use super::match_support::{arm, binding_value, match_of};

pub fn failed_patterns_have_no_side_effects_and_non_exhaustive_match_errors() {
    let module = parse_ok(
        "let only_int = match 1 {\n\
    n: int => n,\n\
}\n\
let guarded = match 2 {\n\
    n: int if n > 1 => n,\n\
}\n",
    );
    let types = resolve_module(&module).expect("types resolve");
    compile_module(&module).expect("match compiles");

    let only_int = match_of(&module, "only_int");
    let guard_calls = Rc::new(Cell::new(0));
    let body_calls = Rc::new(Cell::new(0));
    let guard_counter = Rc::clone(&guard_calls);
    let body_counter = Rc::clone(&body_calls);
    let mut arms: Vec<Box<dyn MatchArm + '_>> = vec![arm(
        &only_int.arms[0].pattern,
        Some(Box::new(move |_| {
            guard_counter.set(guard_counter.get() + 1);
            Ok(Value::TRUE)
        })),
        Box::new(move |_| {
            body_counter.set(body_counter.get() + 1);
            Ok(Value::from_i48(1))
        }),
    )];
    let error = evaluate_match(Value::TRUE, &types, &mut arms)
        .expect_err("typed binding must fail for bool");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "Non-exhaustive match");
    assert_eq!(guard_calls.get(), 0);
    assert_eq!(body_calls.get(), 0);

    let mut arms: Vec<Box<dyn MatchArm + '_>> = vec![arm(
        &only_int.arms[0].pattern,
        None,
        Box::new(|bindings| Ok(binding_value(bindings, "n"))),
    )];
    let matched = evaluate_match(Value::from_i48(5), &types, &mut arms).expect("typed binding");
    assert_eq!(
        matched.bindings,
        vec![("n".to_string(), Value::from_i48(5))]
    );

    assert_eq!(
        bind_destructuring_with_types(&only_int.arms[0].pattern, Value::TRUE, Some(&types))
            .expect_err("typed destructuring must fail"),
        elara::compiler::PatternBindError {
            status: ElaraStatus::ErrRuntime,
            message: "Pattern match failed".to_string()
        }
    );

    let guarded = match_of(&module, "guarded");
    let guard_calls = Rc::new(Cell::new(0));
    let body_calls = Rc::new(Cell::new(0));
    let guard_counter = Rc::clone(&guard_calls);
    let body_counter = Rc::clone(&body_calls);
    let mut arms: Vec<Box<dyn MatchArm + '_>> = vec![arm(
        &guarded.arms[0].pattern,
        Some(Box::new(move |bindings| {
            guard_counter.set(guard_counter.get() + 1);
            let n = binding_value(bindings, "n");
            Ok(Value::from_bool(n.to_i64().is_some_and(|value| value > 1)))
        })),
        Box::new(move |bindings| {
            body_counter.set(body_counter.get() + 1);
            Ok(binding_value(bindings, "n"))
        }),
    )];
    let matched = evaluate_match(Value::from_i48(2), &types, &mut arms).expect("guard passes");
    assert_eq!(matched.value, Value::from_i48(2));
    assert_eq!(guard_calls.get(), 1);
    assert_eq!(body_calls.get(), 1);

    let zero_arms = parse_ok("let x = match 1 {\n}\n");
    let error = compile_module(&zero_arms).expect_err("zero-arm match must fail");
    assert_eq!(error.status, ElaraStatus::ErrSyntax);
    assert_eq!(error.message, "match requires at least one arm");
}
