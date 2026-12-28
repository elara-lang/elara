use crate::common::parse_ok;
use elara::ast::*;

pub fn check_terminators_and_block_values() {
    let module = parse_ok(
        "let a = 1\n\nlet b = 2; let c = 3;\nif a {\n    b\n} else {\n    c;\n}\n{\n    1\n    2\n}\n{\n    1;\n}\n",
    );
    assert_eq!(module.statements.len(), 6);

    match &module.statements[0].kind {
        StmtKind::Var(var) => assert_eq!(var.kind, BindingKind::Let),
        _ => panic!("expected let"),
    }
    assert!(matches!(module.statements[1].kind, StmtKind::Var(_)));
    assert!(matches!(module.statements[2].kind, StmtKind::Var(_)));

    match &module.statements[3].kind {
        StmtKind::If(if_expr) => {
            assert!(matches!(
                if_expr.then_block.value_expression().map(|expr| &expr.kind),
                Some(ExprKind::Ident(name)) if name == "b"
            ));
            match if_expr.else_branch.as_deref() {
                Some(ElseBranch::Block(block)) => assert!(block.value_expression().is_none()),
                _ => panic!("expected else block"),
            }
        }
        _ => panic!("expected if statement"),
    }

    match &module.statements[4].kind {
        StmtKind::Block(block) => {
            assert!(matches!(
                block.value_expression().map(|expr| &expr.kind),
                Some(ExprKind::Literal(Literal::Int(2)))
            ));
            match &block.statements[1].kind {
                StmtKind::Expr(expr_stmt) => assert!(!expr_stmt.has_semicolon),
                _ => panic!("expected expression statement"),
            }
        }
        _ => panic!("expected block"),
    }

    match &module.statements[5].kind {
        StmtKind::Block(block) => {
            assert!(block.value_expression().is_none());
            match &block.statements[0].kind {
                StmtKind::Expr(expr_stmt) => assert!(expr_stmt.has_semicolon),
                _ => panic!("expected expression statement"),
            }
        }
        _ => panic!("expected block"),
    }
}

pub fn check_brace_disambiguation() {
    let module = parse_ok(
        "type Point = struct { x: int, y: int }\nlet origin = Point { x: 0, y: 0 }\nlet shorthand = Point { x }\nlet map = { a: 1, [\"key\"]: 2, b }\nlet empty_map = {}\nlet cond = if true { 1 } else { 2 }\nmatch flag {\n    true => { let inside = 1 },\n    _ => ({ k: 1 }),\n}\n{\n    let block_local = 1\n}\nlet annotated: int = 1\nlet (left: int, right) = (1, 2)\nlet (x, y): (int, int) = (1, 2)\nlet inferred = 1\n",
    );
    assert_eq!(module.statements.len(), 12);

    match &module.statements[1].kind {
        StmtKind::Var(var) => match &var.init.as_ref().unwrap().kind {
            ExprKind::StructLiteral { type_name, fields } => {
                assert_eq!(type_name, "Point");
                assert_eq!(fields.len(), 2);
                assert_eq!(fields[0].name, "x");
                assert!(matches!(
                    fields[0].value.kind,
                    ExprKind::Literal(Literal::Int(0))
                ));
                assert_eq!(fields[1].name, "y");
            }
            _ => panic!("expected struct literal"),
        },
        _ => panic!("expected let"),
    }

    match &module.statements[2].kind {
        StmtKind::Var(var) => match &var.init.as_ref().unwrap().kind {
            ExprKind::StructLiteral { type_name, fields } => {
                assert_eq!(type_name, "Point");
                assert_eq!(fields.len(), 1);
                assert_eq!(fields[0].name, "x");
                assert!(matches!(
                    &fields[0].value.kind,
                    ExprKind::Ident(name) if name == "x"
                ));
            }
            _ => panic!("expected shorthand struct literal"),
        },
        _ => panic!("expected let"),
    }

    match &module.statements[3].kind {
        StmtKind::Var(var) => match &var.init.as_ref().unwrap().kind {
            ExprKind::Map(entries) => {
                assert_eq!(entries.len(), 3);
                assert!(matches!(&entries[0].key, MapKey::Ident(name) if name == "a"));
                assert!(matches!(
                    entries[0].value.kind,
                    ExprKind::Literal(Literal::Int(1))
                ));
                match &entries[1].key {
                    MapKey::Computed(expr) => assert!(matches!(
                        &expr.kind,
                        ExprKind::Literal(Literal::String(bytes)) if bytes == b"key"
                    )),
                    _ => panic!("expected computed map key"),
                }
                assert!(matches!(
                    &entries[2].key,
                    MapKey::Ident(name) if name == "b"
                ));
                assert!(matches!(
                    &entries[2].value.kind,
                    ExprKind::Ident(name) if name == "b"
                ));
            }
            _ => panic!("expected map literal"),
        },
        _ => panic!("expected let"),
    }

    match &module.statements[4].kind {
        StmtKind::Var(var) => match &var.init.as_ref().unwrap().kind {
            ExprKind::Map(entries) => assert!(entries.is_empty()),
            _ => panic!("expected empty map literal"),
        },
        _ => panic!("expected let"),
    }

    match &module.statements[5].kind {
        StmtKind::Var(var) => match &var.init.as_ref().unwrap().kind {
            ExprKind::If(if_expr) => {
                assert!(matches!(
                    if_expr.then_block.value_expression().map(|expr| &expr.kind),
                    Some(ExprKind::Literal(Literal::Int(1)))
                ));
                match if_expr.else_branch.as_deref() {
                    Some(ElseBranch::Block(block)) => {
                        assert!(matches!(
                            block.value_expression().map(|expr| &expr.kind),
                            Some(ExprKind::Literal(Literal::Int(2)))
                        ));
                    }
                    _ => panic!("expected else block"),
                }
            }
            _ => panic!("expected if expression"),
        },
        _ => panic!("expected let"),
    }

    match &module.statements[6].kind {
        StmtKind::Match(match_expr) => {
            assert_eq!(match_expr.arms.len(), 2);
            match &match_expr.arms[0].body {
                MatchArmBody::Block(block) => assert!(block.value_expression().is_none()),
                _ => panic!("expected match arm block"),
            }
            match &match_expr.arms[1].body {
                MatchArmBody::Expr(expr) => match &expr.kind {
                    ExprKind::Map(entries) => assert_eq!(entries.len(), 1),
                    _ => panic!("expected parenthesized map expression"),
                },
                _ => panic!("expected match arm expression"),
            }
        }
        _ => panic!("expected match"),
    }

    match &module.statements[7].kind {
        StmtKind::Block(block) => {
            assert_eq!(block.statements.len(), 1);
            assert!(matches!(block.statements[0].kind, StmtKind::Var(_)));
            assert!(block.value_expression().is_none());
        }
        _ => panic!("expected block statement"),
    }

    match &module.statements[8].kind {
        StmtKind::Var(var) => {
            assert!(matches!(
                var.type_ann.as_ref().unwrap().kind,
                TypeExprKind::Named(_)
            ));
            assert_eq!(
                var.pattern.kind,
                PatternKind::Ident {
                    name: "annotated".to_string(),
                    ty: None,
                }
            );
        }
        _ => panic!("expected let"),
    }

    match &module.statements[9].kind {
        StmtKind::Var(var) => {
            assert!(var.type_ann.is_none());
            match &var.pattern.kind {
                PatternKind::Tuple(elements) => {
                    assert!(matches!(
                        &elements[0].kind,
                        PatternKind::Ident { name, ty: Some(ty) }
                            if name == "left"
                                && matches!(ty.kind, TypeExprKind::Named(_))
                    ));
                    assert!(matches!(
                        &elements[1].kind,
                        PatternKind::Ident { name, ty: None } if name == "right"
                    ));
                }
                _ => panic!("expected tuple pattern"),
            }
        }
        _ => panic!("expected let"),
    }

    match &module.statements[10].kind {
        StmtKind::Var(var) => {
            match &var.type_ann.as_ref().unwrap().kind {
                TypeExprKind::Tuple(elements) => {
                    assert_eq!(elements.len(), 2);
                    assert!(matches!(elements[0].kind, TypeExprKind::Named(_)));
                    assert!(matches!(elements[1].kind, TypeExprKind::Named(_)));
                }
                _ => panic!("expected tuple declaration annotation"),
            }
            match &var.pattern.kind {
                PatternKind::Tuple(elements) => {
                    for element in elements {
                        assert!(matches!(&element.kind, PatternKind::Ident { ty: None, .. }));
                    }
                }
                _ => panic!("expected tuple pattern"),
            }
        }
        _ => panic!("expected let"),
    }

    match &module.statements[11].kind {
        StmtKind::Var(var) => {
            assert!(var.type_ann.is_none());
            assert_eq!(
                var.pattern.kind,
                PatternKind::Ident {
                    name: "inferred".to_string(),
                    ty: None,
                }
            );
        }
        _ => panic!("expected let"),
    }

    let module = parse_ok("let p = Point { x: 1 }\ntype Point = struct { x: int }\n");
    match &module.statements[0].kind {
        StmtKind::Var(var) => assert!(matches!(
            &var.init.as_ref().unwrap().kind,
            ExprKind::StructLiteral { type_name, .. } if type_name == "Point"
        )),
        _ => panic!("expected let"),
    }
}
