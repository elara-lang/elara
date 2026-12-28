mod common;

use common::parse_ok;
use elara::compiler::{
    CompiledBlockValue, CompiledElseBranch, CompiledExprKind, ConstValue, Truthiness,
    compile_module,
};

#[test]
fn if_expressions_lower_truthiness_branch_values_else_if_chains_and_nil() {
    let source = "\
let a = if nil { 1 } else if false { 2 } else { 3 }\n\
let b = if 0 { \"yes\" }\n\
let c = if \"\" { \"yes\" } else { \"no\" }\n\
if true { let x = 1; x; }\n\
if true { let y = 2; y }\n\
fn choose(v: any) = if v { 10 } else if v == nil { 20 } else { 30 }\n";
    let module = parse_ok(source);
    let compiled = compile_module(&module).expect("if expressions compile");
    assert_eq!(compiled.ifs.len(), 5);

    let first = &compiled.ifs[0];
    assert_eq!(
        first.condition.kind,
        CompiledExprKind::Literal(ConstValue::Nil)
    );
    assert_eq!(first.truthiness, Truthiness::AlwaysFalsy);
    assert!(!first.missing_else_yields_nil());
    let CompiledBlockValue::Expr(then_value) = &first.then_branch.value else {
        panic!("expected then branch value");
    };
    assert_eq!(
        then_value.kind,
        CompiledExprKind::Literal(ConstValue::Int(1))
    );
    let Some(CompiledElseBranch::If(inner)) = &first.else_branch else {
        panic!("expected else-if chain");
    };
    assert_eq!(
        inner.condition.kind,
        CompiledExprKind::Literal(ConstValue::Bool(false))
    );
    assert_eq!(inner.truthiness, Truthiness::AlwaysFalsy);
    assert!(!inner.missing_else_yields_nil());
    let CompiledBlockValue::Expr(inner_then) = &inner.then_branch.value else {
        panic!("expected inner then value");
    };
    assert_eq!(
        inner_then.kind,
        CompiledExprKind::Literal(ConstValue::Int(2))
    );
    let Some(CompiledElseBranch::Block(else_branch)) = &inner.else_branch else {
        panic!("expected final else block");
    };
    let CompiledBlockValue::Expr(else_value) = &else_branch.value else {
        panic!("expected final else value");
    };
    assert_eq!(
        else_value.kind,
        CompiledExprKind::Literal(ConstValue::Int(3))
    );

    let missing_else = &compiled.ifs[1];
    assert_eq!(
        missing_else.condition.kind,
        CompiledExprKind::Literal(ConstValue::Int(0))
    );
    assert_eq!(missing_else.truthiness, Truthiness::AlwaysTruthy);
    assert!(missing_else.missing_else_yields_nil());
    assert!(missing_else.else_branch.is_none());

    let empty_string = &compiled.ifs[2];
    assert_eq!(
        empty_string.condition.kind,
        CompiledExprKind::Literal(ConstValue::String(String::new()))
    );
    assert_eq!(empty_string.truthiness, Truthiness::AlwaysTruthy);
    let Some(CompiledElseBranch::Block(empty_else)) = &empty_string.else_branch else {
        panic!("expected else block");
    };
    let CompiledBlockValue::Expr(empty_value) = &empty_else.value else {
        panic!("expected else expression");
    };
    assert_eq!(
        empty_value.kind,
        CompiledExprKind::Literal(ConstValue::String("no".to_string()))
    );

    let discarded = &compiled.ifs[3];
    assert_eq!(
        discarded.condition.kind,
        CompiledExprKind::Literal(ConstValue::Bool(true))
    );
    assert_eq!(discarded.truthiness, Truthiness::AlwaysTruthy);
    assert_eq!(discarded.then_branch.value, CompiledBlockValue::Nil);
    assert!(discarded.missing_else_yields_nil());

    let block_value = &compiled.ifs[4];
    let CompiledBlockValue::Expr(local_value) = &block_value.then_branch.value else {
        panic!("expected block local value");
    };
    assert_eq!(
        local_value.kind,
        CompiledExprKind::Local {
            name: "y".to_string(),
            register: Some(4)
        }
    );

    let choose = compiled.function("choose").expect("choose function");
    assert_eq!(choose.ifs.len(), 1);
    let choose_if = &choose.ifs[0];
    assert_eq!(
        choose_if.condition.kind,
        CompiledExprKind::Local {
            name: "v".to_string(),
            register: Some(0)
        }
    );
    assert_eq!(choose_if.truthiness, Truthiness::Dynamic);
    let CompiledBlockValue::Expr(choose_then) = &choose_if.then_branch.value else {
        panic!("expected choose then value");
    };
    assert_eq!(
        choose_then.kind,
        CompiledExprKind::Literal(ConstValue::Int(10))
    );
    let Some(CompiledElseBranch::If(choose_inner)) = &choose_if.else_branch else {
        panic!("expected choose else-if");
    };
    assert_eq!(choose_inner.truthiness, Truthiness::Dynamic);
    let CompiledBlockValue::Expr(choose_inner_then) = &choose_inner.then_branch.value else {
        panic!("expected choose inner then");
    };
    assert_eq!(
        choose_inner_then.kind,
        CompiledExprKind::Literal(ConstValue::Int(20))
    );
    let Some(CompiledElseBranch::Block(choose_else)) = &choose_inner.else_branch else {
        panic!("expected choose else block");
    };
    let CompiledBlockValue::Expr(choose_else_value) = &choose_else.value else {
        panic!("expected choose else value");
    };
    assert_eq!(
        choose_else_value.kind,
        CompiledExprKind::Literal(ConstValue::Int(30))
    );
}
