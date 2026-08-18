use elara::ast::{
    AssignOp, BindingKind, DeferBody, ElseBranch, EnumPatternPayload, ExportItem, ExprKind, FnBody,
    ImportKind, Literal, MatchArmBody, Module, PatternKind, StmtKind, TypeDef, TypeExpr,
    TypeExprKind,
};
use elara::parser::{Parser, parse_module};
use elara::status::ElaraStatus;

fn parse_ok(source: &str) -> Module {
    parse_module(source).unwrap_or_else(|error| panic!("parse failed: {}", error.message))
}

#[test]
fn parser_builds_statements_blocks_types_patterns_and_expressions() {
    let module = parse_ok("import \"math\" as m\nimport { sin as s, cos } from \"math\"\n");
    assert_eq!(module.statements.len(), 2);
    match &module.statements[0].kind {
        StmtKind::Import(import) => match &import.kind {
            ImportKind::Module { specifier, alias } => {
                assert_eq!(specifier, "math");
                assert_eq!(alias.as_deref(), Some("m"));
            }
            _ => panic!("expected module import"),
        },
        _ => panic!("expected import statement"),
    }
    match &module.statements[1].kind {
        StmtKind::Import(import) => match &import.kind {
            ImportKind::Named { items, specifier } => {
                assert_eq!(specifier, "math");
                assert_eq!(items.len(), 2);
                assert_eq!(items[0].name, "sin");
                assert_eq!(items[0].alias.as_deref(), Some("s"));
                assert_eq!(items[1].name, "cos");
                assert_eq!(items[1].alias, None);
            }
            _ => panic!("expected named import"),
        },
        _ => panic!("expected import statement"),
    }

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

    let module = parse_ok(
        "export fn add(a: int, b: int) -> int { return a }\nfn make(x: int) = x\nfn Point:norm() -> int { return 1 }\nfn varargs(a: int, ...rest) -> int { return a }\nexport let answer: int = 42\nexport var mutable = true\nexport const LIMIT = 100\nexport { answer, mutable }\n",
    );
    assert_eq!(module.statements.len(), 8);
    match &module.statements[0].kind {
        StmtKind::Export(export) => match &export.item {
            ExportItem::Fn(func) => {
                assert_eq!(func.name, "add");
                assert_eq!(func.method_type, None);
                assert_eq!(func.params.params.len(), 2);
                assert_eq!(func.params.params[0].name, "a");
                assert_eq!(
                    func.params.params[0].ty.as_ref().unwrap().kind,
                    TypeExprKind::Named("int".to_string())
                );
                assert_eq!(
                    func.return_type.as_ref().unwrap().kind,
                    TypeExprKind::Named("int".to_string())
                );
                match &func.body {
                    FnBody::Block(block) => match &block.statements[0].kind {
                        StmtKind::Return(Some(value)) => match &value.kind {
                            ExprKind::Ident(name) => assert_eq!(name, "a"),
                            _ => panic!("expected ident"),
                        },
                        _ => panic!("expected return"),
                    },
                    _ => panic!("expected block body"),
                }
            }
            _ => panic!("expected function export"),
        },
        _ => panic!("expected export"),
    }
    match &module.statements[1].kind {
        StmtKind::Fn(func) => {
            assert_eq!(func.name, "make");
            match &func.body {
                FnBody::Expr(expr) => match &expr.kind {
                    ExprKind::Ident(name) => assert_eq!(name, "x"),
                    _ => panic!("expected ident body"),
                },
                _ => panic!("expected expression body"),
            }
        }
        _ => panic!("expected function declaration"),
    }
    match &module.statements[2].kind {
        StmtKind::Fn(func) => {
            assert_eq!(func.method_type.as_deref(), Some("Point"));
            assert_eq!(func.name, "norm");
        }
        _ => panic!("expected method declaration"),
    }
    match &module.statements[3].kind {
        StmtKind::Fn(func) => {
            assert_eq!(func.params.params.len(), 1);
            assert_eq!(func.params.variadic.as_ref().unwrap().name, "rest");
        }
        _ => panic!("expected variadic function"),
    }
    match &module.statements[4].kind {
        StmtKind::Export(export) => match &export.item {
            ExportItem::Var(var) => {
                assert_eq!(var.kind, BindingKind::Let);
                assert_eq!(
                    var.type_ann.as_ref().unwrap().kind,
                    TypeExprKind::Named("int".to_string())
                );
                match var.init.as_ref().unwrap().kind {
                    ExprKind::Literal(Literal::Int(42)) => {}
                    _ => panic!("expected int literal"),
                }
            }
            _ => panic!("expected variable export"),
        },
        _ => panic!("expected export"),
    }
    match &module.statements[5].kind {
        StmtKind::Export(export) => match &export.item {
            ExportItem::Var(var) => {
                assert_eq!(var.kind, BindingKind::Var);
                match var.init.as_ref().unwrap().kind {
                    ExprKind::Literal(Literal::Bool(true)) => {}
                    _ => panic!("expected bool literal"),
                }
            }
            _ => panic!("expected variable export"),
        },
        _ => panic!("expected export"),
    }
    match &module.statements[6].kind {
        StmtKind::Export(export) => match &export.item {
            ExportItem::Var(var) => assert_eq!(var.kind, BindingKind::Const),
            _ => panic!("expected constant export"),
        },
        _ => panic!("expected export"),
    }
    match &module.statements[7].kind {
        StmtKind::Export(export) => match &export.item {
            ExportItem::Names(names) => {
                assert_eq!(names.len(), 2);
                assert_eq!(names[0].name, "answer");
                assert_eq!(names[1].name, "mutable");
            }
            _ => panic!("expected name list export"),
        },
        _ => panic!("expected export"),
    }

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

    let module = parse_ok("\nlet x = 1\n");
    assert_eq!(module.statements[0].span.line, 2);
    assert_eq!(module.statements[0].span.column, 1);
    assert!(module.statements[0].span.start < module.statements[0].span.end);

    let error = Parser::new("let = 1").parse_module().unwrap_err();
    assert_eq!(error.status, ElaraStatus::ErrSyntax);
    assert!(error.message.contains("expected pattern"));
    assert!(error.message.contains("found '='"));
}

#[test]
fn parser_rejects_alternative_patterns_binding_different_names() {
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
