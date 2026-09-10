use crate::common::*;

use elara::ast::{ExprKind, MatchExpr, Module, Pattern};
use elara::compiler::{MatchArm, MatchRuntimeError};
use elara::value::Value;

pub type GuardFn<'a> = Box<dyn FnMut(&[(String, Value)]) -> Result<Value, MatchRuntimeError> + 'a>;
pub type BodyFn<'a> = Box<dyn FnMut(&[(String, Value)]) -> Result<Value, MatchRuntimeError> + 'a>;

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

pub fn arm<'a>(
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

pub fn match_of<'a>(module: &'a Module, name: &str) -> &'a MatchExpr {
    let var = find_var(module, name);
    let Some(init) = &var.init else {
        panic!("missing initializer for {name}");
    };
    let ExprKind::Match(match_expr) = &init.kind else {
        panic!("expected match initializer for {name}");
    };
    match_expr
}

pub fn noop_body(value: i64) -> BodyFn<'static> {
    Box::new(move |_| Ok(Value::from_i48(value)))
}

pub fn binding_value(bindings: &[(String, Value)], name: &str) -> Value {
    bindings
        .iter()
        .find_map(|(bound, value)| (bound == name).then_some(*value))
        .expect("missing binding")
}
