use crate::common::parse_ok;
use elara::ast::*;

pub fn check_control_flow() {
    let module = parse_ok(
        "let flag = false\nif flag {\n    let inside = 1\n} else if true {\n    let other = 2\n} else {\n    let last = 3\n}\nwhile flag {\n    break\n}\nloop {\n    continue\n}\nfor item, index in items {\n    let body = item\n}\ndefer { let cleanup = 1 }\ndefer let deferred = 2\nreturn\nreturn flag\nbreak\ncontinue\n{\n    let nested = 5\n}\nx = 10\nx += 1\n",
    );
    assert_eq!(module.statements.len(), 14);
    match &module.statements[0].kind {
        StmtKind::Var(var) => {
            assert_eq!(var.kind, BindingKind::Let);
            match &var.pattern.kind {
                PatternKind::Ident { name, .. } => assert_eq!(name, "flag"),
                _ => panic!("expected ident pattern"),
            }
            match var.init.as_ref().unwrap().kind {
                ExprKind::Literal(Literal::Bool(false)) => {}
                _ => panic!("expected false literal"),
            }
        }
        _ => panic!("expected let declaration"),
    }
    match &module.statements[1].kind {
        StmtKind::If(if_expr) => {
            match &if_expr.condition.kind {
                ExprKind::Ident(name) => assert_eq!(name, "flag"),
                _ => panic!("expected ident condition"),
            }
            assert_eq!(if_expr.then_block.statements.len(), 1);
            match if_expr.else_branch.as_deref() {
                Some(ElseBranch::If(nested_if)) => {
                    match &nested_if.condition.kind {
                        ExprKind::Literal(Literal::Bool(true)) => {}
                        _ => panic!("expected true condition"),
                    }
                    assert!(matches!(
                        nested_if.else_branch.as_deref(),
                        Some(ElseBranch::Block(_))
                    ));
                }
                _ => panic!("expected else-if"),
            }
        }
        _ => panic!("expected if statement"),
    }
    match &module.statements[2].kind {
        StmtKind::While(while_stmt) => {
            assert_eq!(while_stmt.body.statements.len(), 1);
            assert!(matches!(
                while_stmt.body.statements[0].kind,
                StmtKind::Break
            ));
        }
        _ => panic!("expected while statement"),
    }
    match &module.statements[3].kind {
        StmtKind::Loop(loop_stmt) => {
            assert_eq!(loop_stmt.body.statements.len(), 1);
            assert!(matches!(
                loop_stmt.body.statements[0].kind,
                StmtKind::Continue
            ));
        }
        _ => panic!("expected loop statement"),
    }
    match &module.statements[4].kind {
        StmtKind::For(for_stmt) => {
            assert_eq!(for_stmt.bindings.patterns.len(), 2);
            assert_eq!(
                for_stmt.bindings.patterns[0].kind,
                PatternKind::Ident {
                    name: "item".to_string(),
                    ty: None
                }
            );
            assert_eq!(
                for_stmt.bindings.patterns[1].kind,
                PatternKind::Ident {
                    name: "index".to_string(),
                    ty: None
                }
            );
            match &for_stmt.iterable.kind {
                ExprKind::Ident(name) => assert_eq!(name, "items"),
                _ => panic!("expected iterable ident"),
            }
            assert_eq!(for_stmt.body.statements.len(), 1);
        }
        _ => panic!("expected for statement"),
    }
    match &module.statements[5].kind {
        StmtKind::Defer(defer) => match &defer.body {
            DeferBody::Block(block) => assert_eq!(block.statements.len(), 1),
            _ => panic!("expected defer block"),
        },
        _ => panic!("expected defer statement"),
    }
    match &module.statements[6].kind {
        StmtKind::Defer(defer) => match &defer.body {
            DeferBody::Var(var) => assert_eq!(var.kind, BindingKind::Let),
            _ => panic!("expected defer declaration"),
        },
        _ => panic!("expected defer statement"),
    }
    assert!(matches!(module.statements[7].kind, StmtKind::Return(None)));
    match &module.statements[8].kind {
        StmtKind::Return(Some(value)) => match &value.kind {
            ExprKind::Ident(name) => assert_eq!(name, "flag"),
            _ => panic!("expected ident return"),
        },
        _ => panic!("expected return value"),
    }
    assert!(matches!(module.statements[9].kind, StmtKind::Break));
    assert!(matches!(module.statements[10].kind, StmtKind::Continue));
    match &module.statements[11].kind {
        StmtKind::Block(block) => assert_eq!(block.statements.len(), 1),
        _ => panic!("expected block statement"),
    }
    match &module.statements[12].kind {
        StmtKind::Assign { op, target, value } => {
            assert_eq!(*op, AssignOp::Assign);
            assert!(matches!(&target.kind, ExprKind::Ident(name) if name == "x"));
            assert!(matches!(value.kind, ExprKind::Literal(Literal::Int(10))));
        }
        _ => panic!("expected assignment"),
    }
    match &module.statements[13].kind {
        StmtKind::Assign { op, value, .. } => {
            assert_eq!(*op, AssignOp::AddAssign);
            assert!(matches!(value.kind, ExprKind::Literal(Literal::Int(1))));
        }
        _ => panic!("expected compound assignment"),
    }
}

pub fn check_match_and_fn_literals() {
    let module = parse_ok(
        "let tuple = (1, 2)\nlet grouped = (1)\nmatch flag {\n    true => 1,\n    _ => { 2 },\n    value if flag => value,\n}\nlet fn_value = fn(a: int) -> int = a\n",
    );
    assert_eq!(module.statements.len(), 4);
    match &module.statements[0].kind {
        StmtKind::Var(var) => match &var.init.as_ref().unwrap().kind {
            ExprKind::Tuple(elements) => {
                assert_eq!(elements.len(), 2);
                assert!(matches!(
                    elements[0].kind,
                    ExprKind::Literal(Literal::Int(1))
                ));
                assert!(matches!(
                    elements[1].kind,
                    ExprKind::Literal(Literal::Int(2))
                ));
            }
            _ => panic!("expected tuple"),
        },
        _ => panic!("expected let"),
    }
    match &module.statements[1].kind {
        StmtKind::Var(var) => match var.init.as_ref().unwrap().kind {
            ExprKind::Literal(Literal::Int(1)) => {}
            _ => panic!("expected grouped literal"),
        },
        _ => panic!("expected let"),
    }
    match &module.statements[2].kind {
        StmtKind::Match(match_expr) => {
            assert!(matches!(&match_expr.subject.kind, ExprKind::Ident(name) if name == "flag"));
            assert_eq!(match_expr.arms.len(), 3);
            assert_eq!(
                match_expr.arms[0].pattern.kind,
                PatternKind::Literal(Literal::Bool(true))
            );
            assert!(matches!(match_expr.arms[0].body, MatchArmBody::Expr(_)));
            assert_eq!(match_expr.arms[1].pattern.kind, PatternKind::Wildcard);
            match &match_expr.arms[1].body {
                MatchArmBody::Block(block) => assert_eq!(block.statements.len(), 1),
                _ => panic!("expected block arm"),
            }
            match &match_expr.arms[2].pattern.kind {
                PatternKind::Ident { name, .. } => assert_eq!(name, "value"),
                _ => panic!("expected ident pattern"),
            }
            assert!(match_expr.arms[2].guard.is_some());
            assert!(matches!(match_expr.arms[2].body, MatchArmBody::Expr(_)));
        }
        _ => panic!("expected match statement"),
    }
    match &module.statements[3].kind {
        StmtKind::Var(var) => match &var.init.as_ref().unwrap().kind {
            ExprKind::Function(func) => match &func.body {
                FnBody::Expr(expr) => {
                    assert!(matches!(&expr.kind, ExprKind::Ident(name) if name == "a"))
                }
                _ => panic!("expected concise function body"),
            },
            _ => panic!("expected function literal"),
        },
        _ => panic!("expected let"),
    }
}
