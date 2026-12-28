use crate::common::parse_ok;
use elara::ast::*;

pub fn check_type_declarations() {
    let module = parse_ok(
        "type Point = struct { x: int, y: int }\ntype Shape = enum { Circle(radius: float), Rect(width: float, height: float), Empty }\ntype Id = int\n",
    );
    assert_eq!(module.statements.len(), 3);
    match &module.statements[0].kind {
        StmtKind::Type(decl) => {
            assert_eq!(decl.name, "Point");
            match &decl.def {
                TypeDef::Struct(fields) => {
                    assert_eq!(fields.len(), 2);
                    assert_eq!(fields[0].name, "x");
                    assert_eq!(fields[0].ty.kind, TypeExprKind::Named("int".to_string()));
                    assert_eq!(fields[1].name, "y");
                }
                _ => panic!("expected struct"),
            }
        }
        _ => panic!("expected type declaration"),
    }
    match &module.statements[1].kind {
        StmtKind::Type(decl) => {
            assert_eq!(decl.name, "Shape");
            match &decl.def {
                TypeDef::Enum(variants) => {
                    assert_eq!(variants.len(), 3);
                    assert_eq!(variants[0].name, "Circle");
                    assert_eq!(variants[0].fields.len(), 1);
                    assert_eq!(variants[0].fields[0].name, "radius");
                    assert_eq!(variants[1].name, "Rect");
                    assert_eq!(variants[1].fields.len(), 2);
                    assert_eq!(variants[2].name, "Empty");
                    assert!(variants[2].fields.is_empty());
                }
                _ => panic!("expected enum"),
            }
        }
        _ => panic!("expected type declaration"),
    }
    match &module.statements[2].kind {
        StmtKind::Type(decl) => match &decl.def {
            TypeDef::Alias(ty) => {
                assert_eq!(ty.kind, TypeExprKind::Named("int".to_string()));
            }
            _ => panic!("expected alias"),
        },
        _ => panic!("expected type declaration"),
    }
}

pub fn check_type_expressions() {
    let module = parse_ok(
        "type MaybePair = (int, string)?\ntype Tuple1 = (int,)\ntype Unit = ()\ntype Group = (int)\ntype Nested = (int, (string, bool))\ntype Box = struct { value: (int, string)?, pair: (int,) }\nfn f(x: int?) -> (int, string)? { return nil }\n",
    );
    assert_eq!(module.statements.len(), 7);
    match &module.statements[0].kind {
        StmtKind::Type(decl) => match &decl.def {
            TypeDef::Alias(TypeExpr {
                kind: TypeExprKind::Optional(inner),
                ..
            }) => match &inner.kind {
                TypeExprKind::Tuple(elements) => {
                    assert_eq!(elements.len(), 2);
                    assert_eq!(elements[0].kind, TypeExprKind::Named("int".to_string()));
                    assert_eq!(elements[1].kind, TypeExprKind::Named("string".to_string()));
                }
                _ => panic!("expected tuple"),
            },
            _ => panic!("expected optional tuple alias"),
        },
        _ => panic!("expected type"),
    }
    match &module.statements[1].kind {
        StmtKind::Type(decl) => match &decl.def {
            TypeDef::Alias(TypeExpr {
                kind: TypeExprKind::Tuple(elements),
                ..
            }) => {
                assert_eq!(elements.len(), 1);
                assert_eq!(elements[0].kind, TypeExprKind::Named("int".to_string()));
            }
            _ => panic!("expected one-tuple type"),
        },
        _ => panic!("expected type"),
    }
    match &module.statements[2].kind {
        StmtKind::Type(decl) => match &decl.def {
            TypeDef::Alias(TypeExpr {
                kind: TypeExprKind::Tuple(elements),
                ..
            }) => assert!(elements.is_empty()),
            _ => panic!("expected unit tuple type"),
        },
        _ => panic!("expected type"),
    }
    match &module.statements[3].kind {
        StmtKind::Type(decl) => match &decl.def {
            TypeDef::Alias(TypeExpr {
                kind: TypeExprKind::Named(name),
                ..
            }) => assert_eq!(name, "int"),
            _ => panic!("expected grouping to normalize to named type"),
        },
        _ => panic!("expected type"),
    }
    match &module.statements[4].kind {
        StmtKind::Type(decl) => match &decl.def {
            TypeDef::Alias(TypeExpr {
                kind: TypeExprKind::Tuple(elements),
                ..
            }) => {
                assert_eq!(elements.len(), 2);
                assert_eq!(elements[0].kind, TypeExprKind::Named("int".to_string()));
                match &elements[1].kind {
                    TypeExprKind::Tuple(inner) => {
                        assert_eq!(inner.len(), 2);
                        assert_eq!(inner[0].kind, TypeExprKind::Named("string".to_string()));
                        assert_eq!(inner[1].kind, TypeExprKind::Named("bool".to_string()));
                    }
                    _ => panic!("expected nested tuple"),
                }
            }
            _ => panic!("expected nested tuple"),
        },
        _ => panic!("expected type"),
    }
    match &module.statements[5].kind {
        StmtKind::Type(decl) => match &decl.def {
            TypeDef::Struct(fields) => {
                assert_eq!(fields.len(), 2);
                match &fields[0].ty.kind {
                    TypeExprKind::Optional(inner) => {
                        assert!(matches!(inner.kind, TypeExprKind::Tuple(_)));
                    }
                    _ => panic!("expected optional tuple field"),
                }
                assert!(matches!(fields[1].ty.kind, TypeExprKind::Tuple(_)));
            }
            _ => panic!("expected struct"),
        },
        _ => panic!("expected type"),
    }
    match &module.statements[6].kind {
        StmtKind::Fn(func) => {
            assert!(matches!(
                func.params.params[0].ty.as_ref().unwrap().kind,
                TypeExprKind::Optional(_)
            ));
            match &func.return_type.as_ref().unwrap().kind {
                TypeExprKind::Optional(inner) => {
                    assert!(matches!(inner.kind, TypeExprKind::Tuple(_)));
                }
                _ => panic!("expected optional tuple return"),
            }
        }
        _ => panic!("expected function"),
    }
}
