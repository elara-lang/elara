mod common;

use common::parse_ok;
use elara::compiler::{
    CompiledBlockValue, CompiledExprKind, CompiledLoopKind, ConstValue, LoopControlKind,
    Truthiness, compile_module,
};
use elara::status::ElaraStatus;

fn compile_source(
    source: &str,
) -> Result<elara::compiler::CompiledModule, elara::compiler::CompileError> {
    let module = parse_ok(source);
    compile_module(&module)
}

#[test]
fn break_continue_return_and_defer_interact_in_lifo_order() {
    let source = "\
var outer = 0\n\
while true {\n\
    var inner = 0\n\
    loop {\n\
        inner += 1\n\
        if inner == 2 {\n\
            break\n\
        }\n\
        continue\n\
    }\n\
    outer += 1\n\
    if outer == 2 {\n\
        continue\n\
    }\n\
    break\n\
}\n\
fn ping() {\n\
    loop {\n\
        while false {\n\
            continue\n\
        }\n\
        break\n\
    }\n\
}\n";
    let compiled = compile_source(source).expect("loops compile");
    assert_eq!(compiled.loops.len(), 2);

    let outer = &compiled.loops[0];
    assert_eq!(outer.id, 0);
    assert_eq!(outer.parent, None);
    let CompiledLoopKind::While {
        condition,
        truthiness,
    } = &outer.kind
    else {
        panic!("expected outer while");
    };
    assert_eq!(
        condition.kind,
        CompiledExprKind::Literal(ConstValue::Bool(true))
    );
    assert_eq!(*truthiness, Truthiness::AlwaysTruthy);

    let inner = &compiled.loops[1];
    assert_eq!(inner.id, 1);
    assert_eq!(inner.parent, Some(0));
    assert_eq!(inner.kind, CompiledLoopKind::Loop);

    let controls: Vec<_> = compiled
        .loop_controls
        .iter()
        .map(|control| (control.kind, control.target_loop))
        .collect();
    assert_eq!(
        controls,
        [
            (LoopControlKind::Break, 1),
            (LoopControlKind::Continue, 1),
            (LoopControlKind::Continue, 0),
            (LoopControlKind::Break, 0),
        ]
    );

    let ping = compiled.function("ping").expect("ping function");
    assert_eq!(ping.loops.len(), 2);
    assert_eq!(ping.loops[0].id, 2);
    assert_eq!(ping.loops[0].parent, None);
    assert_eq!(ping.loops[0].kind, CompiledLoopKind::Loop);
    assert_eq!(ping.loops[1].id, 3);
    assert_eq!(ping.loops[1].parent, Some(2));
    let CompiledLoopKind::While {
        condition,
        truthiness,
    } = &ping.loops[1].kind
    else {
        panic!("expected inner while");
    };
    assert_eq!(
        condition.kind,
        CompiledExprKind::Literal(ConstValue::Bool(false))
    );
    assert_eq!(*truthiness, Truthiness::AlwaysFalsy);
    let ping_controls: Vec<_> = ping
        .loop_controls
        .iter()
        .map(|control| (control.kind, control.target_loop))
        .collect();
    assert_eq!(
        ping_controls,
        [(LoopControlKind::Continue, 3), (LoopControlKind::Break, 2),]
    );

    for (source, message) in [
        ("break\n", "break outside loop"),
        ("continue\n", "continue outside loop"),
        ("if true { break }\n", "break outside loop"),
        ("if true { continue }\n", "continue outside loop"),
        ("fn f() { break }\n", "break outside loop"),
        ("fn f() { continue }\n", "continue outside loop"),
        (
            "while true { let f = fn() { break } }\n",
            "break outside loop",
        ),
    ] {
        let error = compile_source(source).expect_err("loop control must fail");
        assert_eq!(error.status, ElaraStatus::ErrSyntax, "source={source}");
        assert_eq!(error.message, message, "source={source}");
    }

    let control_source = "\
fn with_return(value: int) -> int {\n\
    defer { 1 }\n\
    {\n\
        defer { 2 }\n\
        if value > 0 {\n\
            return value\n\
        }\n\
        return 0\n\
    }\n\
}\n\
fn break_defer() -> int {\n\
    defer { 7 }\n\
    loop {\n\
        defer { 8 }\n\
        if true {\n\
            break\n\
        }\n\
    }\n\
    return 9\n\
}\n\
fn continue_defer() {\n\
    loop {\n\
        defer { 10 }\n\
        if true {\n\
            continue\n\
        }\n\
    }\n\
}\n";
    let control = compile_source(control_source).expect("return and defer compile");
    let with_return = control.function("with_return").expect("with_return");
    assert_eq!(
        with_return
            .defers
            .iter()
            .map(|defer| defer.id)
            .collect::<Vec<_>>(),
        [0, 1]
    );
    assert_eq!(with_return.returns.len(), 2);
    for return_stmt in &with_return.returns {
        assert_eq!(return_stmt.defer_order, [1, 0]);
    }
    assert_eq!(
        with_return.returns[0].value.as_ref().expect("value").kind,
        CompiledExprKind::Local {
            name: "value".to_string(),
            register: Some(0)
        }
    );
    assert_eq!(
        with_return.returns[1].value.as_ref().expect("value").kind,
        CompiledExprKind::Literal(ConstValue::Int(0))
    );

    let break_defer = control.function("break_defer").expect("break_defer");
    assert_eq!(
        break_defer
            .defers
            .iter()
            .map(|defer| defer.id)
            .collect::<Vec<_>>(),
        [2, 3]
    );
    let break_loop_id = break_defer.loops[0].id;
    assert_eq!(break_defer.loop_controls.len(), 1);
    assert_eq!(break_defer.loop_controls[0].kind, LoopControlKind::Break);
    assert_eq!(break_defer.loop_controls[0].target_loop, break_loop_id);
    assert_eq!(break_defer.loop_controls[0].defer_order, [3]);
    assert_eq!(break_defer.returns.len(), 1);
    assert_eq!(break_defer.returns[0].defer_order, [2]);
    assert_eq!(
        break_defer.returns[0].value.as_ref().expect("value").kind,
        CompiledExprKind::Literal(ConstValue::Int(9))
    );

    let continue_defer = control.function("continue_defer").expect("continue_defer");
    assert_eq!(
        continue_defer
            .defers
            .iter()
            .map(|defer| defer.id)
            .collect::<Vec<_>>(),
        [4]
    );
    let continue_loop_id = continue_defer.loops[0].id;
    assert_eq!(continue_defer.loop_controls.len(), 1);
    assert_eq!(
        continue_defer.loop_controls[0].kind,
        LoopControlKind::Continue
    );
    assert_eq!(
        continue_defer.loop_controls[0].target_loop,
        continue_loop_id
    );
    assert_eq!(continue_defer.loop_controls[0].defer_order, [4]);
    assert!(continue_defer.returns.is_empty());

    for source in [
        "return\n",
        "return 1\n",
        "if true { return }\n",
        "{ return 1 }\n",
    ] {
        let error = compile_source(source).expect_err("return must fail at module top");
        assert_eq!(error.status, ElaraStatus::ErrSyntax, "source={source}");
        assert_eq!(error.message, "return outside function", "source={source}");
    }

    let nested = compile_source(
        "fn outer() {\n\
    let f = fn() { return 1 }\n\
    return 2\n\
}\n",
    )
    .expect("nested function returns compile");
    let outer = nested.function("outer").expect("outer");
    assert_eq!(outer.returns.len(), 1);
    assert_eq!(
        outer.returns[0].value.as_ref().expect("value").kind,
        CompiledExprKind::Literal(ConstValue::Int(2))
    );
    let inner = nested.function("<anonymous>").expect("inner");
    assert_eq!(inner.returns.len(), 1);
    assert_eq!(
        inner.returns[0].value.as_ref().expect("value").kind,
        CompiledExprKind::Literal(ConstValue::Int(1))
    );

    let suppressed = compile_source("let x = if true { 1; }\n").expect("trailing semicolon");
    assert_eq!(suppressed.ifs[0].then_branch.value, CompiledBlockValue::Nil);
}
