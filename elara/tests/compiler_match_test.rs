mod common;

use std::cell::Cell;
use std::rc::Rc;

use common::parse_ok;
use elara::ast::{
    ExprKind, MatchArmBody, MatchExpr, Module, Pattern, PatternKind, StmtKind, VarDecl,
};
use elara::compiler::{
    MatchArm, MatchRuntimeError, bind_destructuring_with_types, compile_module, evaluate_match,
};
use elara::status::ElaraStatus;
use elara::types::resolve_module;
use elara::value::Value;

type GuardFn<'a> = Box<dyn FnMut(&[(String, Value)]) -> Result<Value, MatchRuntimeError> + 'a>;
type BodyFn<'a> = Box<dyn FnMut(&[(String, Value)]) -> Result<Value, MatchRuntimeError> + 'a>;

struct TestArm<'a> {
    pattern: &'a Pattern,
    guard: Option<GuardFn<'a>>,
    body: BodyFn<'a>,
}

impl MatchArm for TestArm<'_> {
    fn pattern(&self) -> &Pattern {
        self.pattern
    }

    fn evaluate_guard(&mut self, bindings: &[(String, Value)]) -> Result<bool, MatchRuntimeError> {
        match &mut self.guard {
            Some(guard) => Ok(guard(bindings)?.is_truthy()),
            None => Ok(true),
        }
    }

    fn evaluate_body(&mut self, bindings: &[(String, Value)]) -> Result<Value, MatchRuntimeError> {
        (self.body)(bindings)
    }
}

fn arm<'a>(
    pattern: &'a Pattern,
    guard: Option<GuardFn<'a>>,
    body: BodyFn<'a>,
) -> Box<dyn MatchArm + 'a> {
    Box::new(TestArm {
        pattern,
        guard,
        body,
    })
}

fn find_var<'a>(module: &'a Module, name: &str) -> &'a VarDecl {
    for statement in &module.statements {
        if let StmtKind::Var(var) = &statement.kind
            && let PatternKind::Ident { name: bound, .. } = &var.pattern.kind
            && bound == name
        {
            return var;
        }
    }
    panic!("missing binding {name}");
}

fn match_of<'a>(module: &'a Module, name: &str) -> &'a MatchExpr {
    let var = find_var(module, name);
    let Some(init) = &var.init else {
        panic!("missing initializer for {name}");
    };
    let ExprKind::Match(match_expr) = &init.kind else {
        panic!("expected match initializer for {name}");
    };
    match_expr
}

fn noop_body(value: i64) -> BodyFn<'static> {
    Box::new(move |_| Ok(Value::from_i48(value)))
}

fn binding_value(bindings: &[(String, Value)], name: &str) -> Value {
    bindings
        .iter()
        .find_map(|(bound, value)| (bound == name).then_some(*value))
        .expect("missing binding")
}

#[test]
fn match_supports_literals_wildcards_bindings_guards_and_returns_arm_values() {
    let module = parse_ok(
        "let lit = match 1 {\n\
    1 => 10,\n\
    _ => 20,\n\
}\n\
let bind = match 2 {\n\
    n: int if n > 0 => n,\n\
    _ => 0,\n\
}\n\
let guarded = match 0 {\n\
    n: int if n > 0 => n,\n\
    _ => -1,\n\
}\n\
let boxed = match 3 {\n\
    _ => {\n\
        let x = 4\n\
        x + 1\n\
    },\n\
}\n\
let negative = match -1 {\n\
    -1 => 7,\n\
    _ => 0,\n\
}\n",
    );
    let types = resolve_module(&module).expect("types resolve");
    compile_module(&module).expect("match expressions compile");

    let lit = match_of(&module, "lit");
    let mut lit_arms: Vec<Box<dyn MatchArm + '_>> = vec![
        arm(&lit.arms[0].pattern, None, noop_body(10)),
        arm(&lit.arms[1].pattern, None, noop_body(20)),
    ];
    let matched = evaluate_match(Value::from_i48(1), &types, &mut lit_arms).expect("literal");
    assert_eq!(matched.arm_index, 0);
    assert_eq!(matched.value, Value::from_i48(10));
    assert!(matched.bindings.is_empty());
    let mut lit_arms: Vec<Box<dyn MatchArm + '_>> = vec![
        arm(&lit.arms[0].pattern, None, noop_body(10)),
        arm(&lit.arms[1].pattern, None, noop_body(20)),
    ];
    let matched = evaluate_match(Value::from_i48(2), &types, &mut lit_arms).expect("wildcard");
    assert_eq!(matched.arm_index, 1);
    assert_eq!(matched.value, Value::from_i48(20));
    let mut lit_arms: Vec<Box<dyn MatchArm + '_>> = vec![
        arm(&lit.arms[0].pattern, None, noop_body(10)),
        arm(&lit.arms[1].pattern, None, noop_body(20)),
    ];
    let matched =
        evaluate_match(Value::from_f64(1.0), &types, &mut lit_arms).expect("numeric literal");
    assert_eq!(matched.arm_index, 0);
    let mut lit_arms: Vec<Box<dyn MatchArm + '_>> = vec![
        arm(&lit.arms[0].pattern, None, noop_body(10)),
        arm(&lit.arms[1].pattern, None, noop_body(20)),
    ];
    let matched =
        evaluate_match(Value::from_f64(f64::NAN), &types, &mut lit_arms).expect("nan literal");
    assert_eq!(matched.arm_index, 1);

    let negative = match_of(&module, "negative");
    let mut negative_arms: Vec<Box<dyn MatchArm + '_>> = vec![
        arm(&negative.arms[0].pattern, None, noop_body(7)),
        arm(&negative.arms[1].pattern, None, noop_body(0)),
    ];
    let matched =
        evaluate_match(Value::from_i48(-1), &types, &mut negative_arms).expect("negative literal");
    assert_eq!(matched.arm_index, 0);
    assert_eq!(matched.value, Value::from_i48(7));

    let bind = match_of(&module, "bind");
    let guard_calls = Rc::new(Cell::new(0));
    let body_calls = Rc::new(Cell::new(0));
    let guard_counter = Rc::clone(&guard_calls);
    let body_counter = Rc::clone(&body_calls);
    let mut bind_arms: Vec<Box<dyn MatchArm + '_>> = vec![
        arm(
            &bind.arms[0].pattern,
            Some(Box::new(move |bindings| {
                guard_counter.set(guard_counter.get() + 1);
                let value = binding_value(bindings, "n");
                Ok(Value::from_bool(value.to_i64().is_some_and(|n| n > 0)))
            })),
            Box::new(move |bindings| {
                body_counter.set(body_counter.get() + 1);
                Ok(binding_value(bindings, "n"))
            }),
        ),
        arm(&bind.arms[1].pattern, None, noop_body(0)),
    ];
    let matched = evaluate_match(Value::from_i48(2), &types, &mut bind_arms)
        .expect("typed binding and guard");
    assert_eq!(matched.arm_index, 0);
    assert_eq!(matched.value, Value::from_i48(2));
    assert_eq!(
        matched.bindings,
        vec![("n".to_string(), Value::from_i48(2))]
    );
    assert_eq!(guard_calls.get(), 1);
    assert_eq!(body_calls.get(), 1);

    let guard_calls = Rc::new(Cell::new(0));
    let body_calls = Rc::new(Cell::new(0));
    let guard_counter = Rc::clone(&guard_calls);
    let body_counter = Rc::clone(&body_calls);
    let mut bind_arms: Vec<Box<dyn MatchArm + '_>> = vec![
        arm(
            &bind.arms[0].pattern,
            Some(Box::new(move |bindings| {
                guard_counter.set(guard_counter.get() + 1);
                let value = binding_value(bindings, "n");
                Ok(Value::from_bool(value.to_i64().is_some_and(|n| n > 0)))
            })),
            Box::new(move |bindings| {
                body_counter.set(body_counter.get() + 1);
                Ok(binding_value(bindings, "n"))
            }),
        ),
        arm(&bind.arms[1].pattern, None, noop_body(0)),
    ];
    let matched = evaluate_match(Value::from_i48(-1), &types, &mut bind_arms)
        .expect("falsy guard falls through");
    assert_eq!(matched.arm_index, 1);
    assert_eq!(matched.value, Value::from_i48(0));
    assert!(matched.bindings.is_empty());
    assert_eq!(guard_calls.get(), 1);
    assert_eq!(body_calls.get(), 0);

    let guard_calls = Rc::new(Cell::new(0));
    let body_calls = Rc::new(Cell::new(0));
    let guard_counter = Rc::clone(&guard_calls);
    let body_counter = Rc::clone(&body_calls);
    let mut bind_arms: Vec<Box<dyn MatchArm + '_>> = vec![
        arm(
            &bind.arms[0].pattern,
            Some(Box::new(move |bindings| {
                guard_counter.set(guard_counter.get() + 1);
                let value = binding_value(bindings, "n");
                Ok(Value::from_bool(value.to_i64().is_some_and(|n| n > 0)))
            })),
            Box::new(move |bindings| {
                body_counter.set(body_counter.get() + 1);
                Ok(binding_value(bindings, "n"))
            }),
        ),
        arm(&bind.arms[1].pattern, None, noop_body(0)),
    ];
    let matched = evaluate_match(Value::TRUE, &types, &mut bind_arms)
        .expect("type-mismatched binding falls through");
    assert_eq!(matched.arm_index, 1);
    assert_eq!(guard_calls.get(), 0);
    assert_eq!(body_calls.get(), 0);

    let guarded = match_of(&module, "guarded");
    let guard_calls = Rc::new(Cell::new(0));
    let arm0_body_calls = Rc::new(Cell::new(0));
    let arm1_body_calls = Rc::new(Cell::new(0));
    let guard_counter = Rc::clone(&guard_calls);
    let body0_counter = Rc::clone(&arm0_body_calls);
    let body1_counter = Rc::clone(&arm1_body_calls);
    let mut guarded_arms: Vec<Box<dyn MatchArm + '_>> = vec![
        arm(
            &guarded.arms[0].pattern,
            Some(Box::new(move |bindings| {
                guard_counter.set(guard_counter.get() + 1);
                let value = binding_value(bindings, "n");
                Ok(Value::from_bool(value.to_i64().is_some_and(|n| n > 0)))
            })),
            Box::new(move |bindings| {
                body0_counter.set(body0_counter.get() + 1);
                Ok(binding_value(bindings, "n"))
            }),
        ),
        arm(
            &guarded.arms[1].pattern,
            None,
            Box::new(move |_| {
                body1_counter.set(body1_counter.get() + 1);
                Ok(Value::from_i48(-1))
            }),
        ),
    ];
    let matched =
        evaluate_match(Value::from_i48(0), &types, &mut guarded_arms).expect("guarded match");
    assert_eq!(matched.arm_index, 1);
    assert_eq!(matched.value, Value::from_i48(-1));
    assert_eq!(guard_calls.get(), 1);
    assert_eq!(arm0_body_calls.get(), 0);
    assert_eq!(arm1_body_calls.get(), 1);

    let boxed = match_of(&module, "boxed");
    assert!(matches!(boxed.arms[0].body, MatchArmBody::Block(_)));
    let mut boxed_arms: Vec<Box<dyn MatchArm + '_>> =
        vec![arm(&boxed.arms[0].pattern, None, noop_body(5))];
    let matched = evaluate_match(Value::from_i48(3), &types, &mut boxed_arms).expect("block arm");
    assert_eq!(matched.arm_index, 0);
    assert_eq!(matched.value, Value::from_i48(5));
}

#[test]
fn failed_patterns_have_no_side_effects_and_non_exhaustive_match_errors() {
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
