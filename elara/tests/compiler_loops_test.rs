mod common;

use common::parse_ok;
use elara::compiler::{
    CompiledExprKind, CompiledLoopKind, ConstValue, LoopControlKind, Truthiness, compile_module,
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
}
