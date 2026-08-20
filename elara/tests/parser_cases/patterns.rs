use crate::common::parse_ok;
use elara::ast::*;

pub fn check_patterns() {
    let module = parse_ok(
        "let maybe: int? = nil\nlet (a: int, b) = (1, 2)\nlet [first, second, ..rest] = items\nlet [only, ..] = items\nlet Point { x, y: (px, py), .. } = point\nlet Shape.Circle(radius) = shape\nlet Shape.Rect { width, height } = shape\nlet Shape.Empty = shape\nmatch value {\n    -1 => 1,\n    nil | false => 2,\n    (x, y) | (y, x) => 3,\n    typed: int => typed,\n    _ => 4,\n}\n",
    );
    assert_eq!(module.statements.len(), 9);
    match &module.statements[0].kind {
        StmtKind::Var(var) => {
            assert!(matches!(
                var.type_ann.as_ref().unwrap().kind,
                TypeExprKind::Optional(_)
            ));
            assert_eq!(
                var.pattern.kind,
                PatternKind::Ident {
                    name: "maybe".to_string(),
                    ty: None,
                }
            );
        }
        _ => panic!("expected let"),
    }
    match &module.statements[1].kind {
        StmtKind::Var(var) => match &var.pattern.kind {
            PatternKind::Tuple(elements) => {
                assert_eq!(elements.len(), 2);
                match &elements[0].kind {
                    PatternKind::Ident { name, ty } => {
                        assert_eq!(name, "a");
                        assert_eq!(
                            ty.as_ref().unwrap().kind,
                            TypeExprKind::Named("int".to_string())
                        );
                    }
                    _ => panic!("expected typed ident pattern"),
                }
                assert_eq!(
                    elements[1].kind,
                    PatternKind::Ident {
                        name: "b".to_string(),
                        ty: None,
                    }
                );
            }
            _ => panic!("expected tuple pattern"),
        },
        _ => panic!("expected let"),
    }
    match &module.statements[2].kind {
        StmtKind::Var(var) => match &var.pattern.kind {
            PatternKind::Array { elements, rest } => {
                assert_eq!(elements.len(), 2);
                assert_eq!(rest.as_ref().unwrap().as_deref(), Some("rest"));
            }
            _ => panic!("expected array pattern"),
        },
        _ => panic!("expected let"),
    }
    match &module.statements[3].kind {
        StmtKind::Var(var) => match &var.pattern.kind {
            PatternKind::Array { elements, rest } => {
                assert_eq!(elements.len(), 1);
                assert_eq!(rest.as_ref().unwrap().as_deref(), None);
            }
            _ => panic!("expected array pattern"),
        },
        _ => panic!("expected let"),
    }
    match &module.statements[4].kind {
        StmtKind::Var(var) => match &var.pattern.kind {
            PatternKind::Struct {
                name,
                fields,
                has_rest,
            } => {
                assert_eq!(name, "Point");
                assert_eq!(fields.len(), 2);
                assert_eq!(fields[0].name, "x");
                assert!(matches!(fields[0].pattern.kind, PatternKind::Ident { .. }));
                assert_eq!(fields[1].name, "y");
                assert!(matches!(fields[1].pattern.kind, PatternKind::Tuple(_)));
                assert!(*has_rest);
            }
            _ => panic!("expected struct pattern"),
        },
        _ => panic!("expected let"),
    }
    match &module.statements[5].kind {
        StmtKind::Var(var) => match &var.pattern.kind {
            PatternKind::Enum {
                type_name,
                variant,
                payload,
            } => {
                assert_eq!(type_name, "Shape");
                assert_eq!(variant, "Circle");
                assert!(
                    matches!(payload, EnumPatternPayload::Tuple(patterns) if patterns.len() == 1)
                );
            }
            _ => panic!("expected enum pattern"),
        },
        _ => panic!("expected let"),
    }
    match &module.statements[6].kind {
        StmtKind::Var(var) => match &var.pattern.kind {
            PatternKind::Enum {
                type_name,
                variant,
                payload,
            } => {
                assert_eq!(type_name, "Shape");
                assert_eq!(variant, "Rect");
                assert!(
                    matches!(payload, EnumPatternPayload::Struct { fields, .. } if fields.len() == 2)
                );
            }
            _ => panic!("expected enum struct pattern"),
        },
        _ => panic!("expected let"),
    }
    match &module.statements[7].kind {
        StmtKind::Var(var) => match &var.pattern.kind {
            PatternKind::Enum {
                type_name,
                variant,
                payload,
            } => {
                assert_eq!(type_name, "Shape");
                assert_eq!(variant, "Empty");
                assert!(matches!(payload, EnumPatternPayload::Unit));
            }
            _ => panic!("expected unit enum pattern"),
        },
        _ => panic!("expected let"),
    }
    match &module.statements[8].kind {
        StmtKind::Match(match_expr) => {
            assert_eq!(match_expr.arms.len(), 5);
            assert_eq!(
                match_expr.arms[0].pattern.kind,
                PatternKind::Literal(Literal::Int(-1))
            );
            match &match_expr.arms[1].pattern.kind {
                PatternKind::Or(alternatives) => assert_eq!(alternatives.len(), 2),
                _ => panic!("expected alternative pattern"),
            }
            match &match_expr.arms[2].pattern.kind {
                PatternKind::Or(alternatives) => assert_eq!(alternatives.len(), 2),
                _ => panic!("expected tuple alternatives"),
            }
            match &match_expr.arms[3].pattern.kind {
                PatternKind::Ident { name, ty } => {
                    assert_eq!(name, "typed");
                    assert!(matches!(ty.as_ref().unwrap().kind, TypeExprKind::Named(_)));
                }
                _ => panic!("expected typed ident pattern"),
            }
            assert_eq!(match_expr.arms[4].pattern.kind, PatternKind::Wildcard);
        }
        _ => panic!("expected match"),
    }
}
