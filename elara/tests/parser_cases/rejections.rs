use crate::common::parse_ok;
use elara::ast::*;
use elara::parser::parse_module;
use elara::status::ElaraStatus;

pub fn check_alternative_patterns() {
    let error = parse_module("match value { a | b => 1 }").unwrap_err();
    assert_eq!(error.status, ElaraStatus::ErrSyntax);
    assert_eq!(
        error.message,
        "Alternative patterns must bind the same names"
    );

    let error = parse_module("let (a, b) | (a, c) = pair").unwrap_err();
    assert_eq!(error.status, ElaraStatus::ErrSyntax);
    assert_eq!(
        error.message,
        "Alternative patterns must bind the same names"
    );

    let module = parse_ok("match value { (a, b) | (b, a) => 1 }");
    assert_eq!(module.statements.len(), 1);
}

pub fn check_ranges_assignments_and_spread() {
    for source in [
        "let r = 0..10",
        "f(0..10)",
        "return 0..=5",
        "let r = 1 + (0..2)",
        "if 0..1 { }",
        "for i in (0..10) { }",
        "for i in 0..10 ? 1 : 2 { }",
    ] {
        let error = parse_module(source).unwrap_err();
        assert_eq!(error.status, ElaraStatus::ErrSyntax, "source={source}");
        assert_eq!(
            error.message, "Range expression is only valid in a for loop",
            "source={source}"
        );
    }

    for source in [
        "f(x = 1)",
        "let y = a = 1",
        "let y = (a = 1)",
        "let y = 1 + (b = 2)",
        "let y = cond ? a = 1 : b",
    ] {
        let error = parse_module(source).unwrap_err();
        assert_eq!(error.status, ElaraStatus::ErrSyntax, "source={source}");
    }

    for source in [
        "let x = ...arr",
        "return ...arr",
        "let x = (...arr)",
        "let x = 1 + ...arr",
        "let x = { ...arr }",
        "match x { ... => 1 }",
        "type E = enum { V(x: int) }\nlet e = E.V(...args)",
    ] {
        let error = parse_module(source).unwrap_err();
        assert_eq!(error.status, ElaraStatus::ErrSyntax, "source={source}");
        assert_eq!(
            error.message, "Spread is only valid in calls and array literals",
            "source={source}"
        );
    }

    let module = parse_ok(
        "let a = f(1, ...args)\nlet b = [1, ...items]\nlet c = obj:m(1, ...args)\nfor i in 0..10:1+1 { }\n",
    );
    assert_eq!(module.statements.len(), 4);
    match &module.statements[0].kind {
        StmtKind::Var(var) => match &var.init.as_ref().unwrap().kind {
            ExprKind::Call { args, .. } => {
                assert_eq!(args.len(), 2);
                assert!(args[1].spread);
            }
            _ => panic!("expected call"),
        },
        _ => panic!("expected let"),
    }
    match &module.statements[1].kind {
        StmtKind::Var(var) => match &var.init.as_ref().unwrap().kind {
            ExprKind::Array(args) => {
                assert_eq!(args.len(), 2);
                assert!(args[1].spread);
            }
            _ => panic!("expected array"),
        },
        _ => panic!("expected let"),
    }
    match &module.statements[2].kind {
        StmtKind::Var(var) => match &var.init.as_ref().unwrap().kind {
            ExprKind::MethodCall { args, .. } => {
                assert_eq!(args.len(), 2);
                assert!(args[1].spread);
            }
            _ => panic!("expected method call"),
        },
        _ => panic!("expected let"),
    }
    match &module.statements[3].kind {
        StmtKind::For(for_stmt) => match &for_stmt.iterable.kind {
            ExprKind::Range {
                step: Some(step), ..
            } => {
                assert!(matches!(
                    step.kind,
                    ExprKind::Binary {
                        op: BinaryOp::Add,
                        ..
                    }
                ));
            }
            _ => panic!("expected for range with additive step"),
        },
        _ => panic!("expected for"),
    }
}
