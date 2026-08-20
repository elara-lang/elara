use crate::common::parse_ok;
use elara::ast::*;

pub fn check_calls_spread_ranges_enums() {
    let module = parse_ok(
        "type Shape = enum { Circle(radius: float), Empty }\nfn draw(obj: any) { obj:render(1, ...args) }\nlet circle = Shape.Circle(1.5)\nlet empty = Shape.Empty\nlet list = [1, ...rest]\nfor i in 0..10:2 {\n    let v = i\n}\nfor k in 0..=5 {\n    let w = k\n}\n",
    );
    assert_eq!(module.statements.len(), 7);
    match &module.statements[1].kind {
        StmtKind::Fn(func) => match &func.body {
            FnBody::Block(block) => match &block.statements[0].kind {
                StmtKind::Expr(expr_stmt) => match &expr_stmt.expr.kind {
                    ExprKind::MethodCall { name, args, .. } => {
                        assert_eq!(name, "render");
                        assert_eq!(args.len(), 2);
                        assert!(!args[0].spread);
                        assert!(args[1].spread);
                    }
                    _ => panic!("expected method call"),
                },
                _ => panic!("expected expression statement"),
            },
            _ => panic!("expected function block"),
        },
        _ => panic!("expected function declaration"),
    }
    match &module.statements[2].kind {
        StmtKind::Var(var) => match &var.init.as_ref().unwrap().kind {
            ExprKind::EnumConstructor {
                type_name,
                variant,
                args,
            } => {
                assert_eq!(type_name, "Shape");
                assert_eq!(variant, "Circle");
                assert_eq!(args.len(), 1);
            }
            _ => panic!("expected enum constructor"),
        },
        _ => panic!("expected let"),
    }
    match &module.statements[3].kind {
        StmtKind::Var(var) => match &var.init.as_ref().unwrap().kind {
            ExprKind::EnumConstructor {
                type_name,
                variant,
                args,
            } => {
                assert_eq!(type_name, "Shape");
                assert_eq!(variant, "Empty");
                assert!(args.is_empty());
            }
            _ => panic!("expected unit enum constructor"),
        },
        _ => panic!("expected let"),
    }
    match &module.statements[4].kind {
        StmtKind::Var(var) => match &var.init.as_ref().unwrap().kind {
            ExprKind::Array(args) => {
                assert_eq!(args.len(), 2);
                assert!(!args[0].spread);
                assert!(args[1].spread);
            }
            _ => panic!("expected array literal"),
        },
        _ => panic!("expected let"),
    }
    match &module.statements[5].kind {
        StmtKind::For(for_stmt) => match &for_stmt.iterable.kind {
            ExprKind::Range {
                inclusive, step, ..
            } => {
                assert!(!inclusive);
                assert!(matches!(
                    step.as_deref().map(|expr| &expr.kind),
                    Some(ExprKind::Literal(Literal::Int(2)))
                ));
            }
            _ => panic!("expected for range"),
        },
        _ => panic!("expected for statement"),
    }
    match &module.statements[6].kind {
        StmtKind::For(for_stmt) => match &for_stmt.iterable.kind {
            ExprKind::Range {
                inclusive, step, ..
            } => {
                assert!(inclusive);
                assert!(step.is_none());
            }
            _ => panic!("expected inclusive for range"),
        },
        _ => panic!("expected for statement"),
    }
}

pub fn check_interpolation() {
    let module = parse_ok("\"a {1 + 2} b\"\n");
    assert_eq!(module.statements.len(), 1);
    match &module.statements[0].kind {
        StmtKind::Expr(expr_stmt) => match &expr_stmt.expr.kind {
            ExprKind::InterpString(parts) => {
                assert_eq!(parts.len(), 3);
                assert!(matches!(&parts[0], InterpPart::Literal(bytes) if bytes == b"a "));
                match &parts[1] {
                    InterpPart::Expr(expr) => assert!(matches!(
                        expr.kind,
                        ExprKind::Binary {
                            op: BinaryOp::Add,
                            ..
                        }
                    )),
                    _ => panic!("expected interpolated expression"),
                }
                assert!(matches!(&parts[2], InterpPart::Literal(bytes) if bytes == b" b"));
            }
            _ => panic!("expected interpolation expression"),
        },
        _ => panic!("expected expression statement"),
    }
}
