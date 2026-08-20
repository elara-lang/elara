use elara::ast::{
    AssignOp, BinaryOp, BindingKind, DeferBody, ElseBranch, EnumPatternPayload, ExportItem, Expr,
    ExprKind, FnBody, ImportKind, InterpPart, Literal, MapKey, MatchArmBody, Module, PatternKind,
    StmtKind, TypeDef, TypeExpr, TypeExprKind, UnaryOp,
};
use elara::lexer::TokenKind;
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

fn parse_expression(source: &str) -> Expr {
    let module = parse_ok(&format!("let value = {source}\n"));
    match &module.statements[0].kind {
        StmtKind::Var(var) => var.init.clone().expect("initializer"),
        _ => panic!("expected let"),
    }
}

fn parse_for_iterable_expression(source: &str) -> Expr {
    let module = parse_ok(&format!("for item in {source} {{}}\n"));
    match &module.statements[0].kind {
        StmtKind::For(for_stmt) => (*for_stmt.iterable).clone(),
        _ => panic!("expected for"),
    }
}

#[test]
fn parser_precedence_matches_binding_power_table_including_right_assoc_power_and_null_coalesce() {
    assert_eq!(TokenKind::Assign.binding_power(), (10, 9));
    assert_eq!(TokenKind::PlusAssign.binding_power(), (10, 9));
    assert_eq!(TokenKind::StarStarAssign.binding_power(), (10, 9));
    assert_eq!(TokenKind::ShrAssign.binding_power(), (10, 9));
    assert_eq!(TokenKind::Question.binding_power(), (20, 19));
    assert_eq!(TokenKind::QuestionQuestion.binding_power(), (30, 29));
    assert_eq!(TokenKind::KwOr.binding_power(), (40, 41));
    assert_eq!(TokenKind::KwAnd.binding_power(), (50, 51));
    assert_eq!(TokenKind::Eq.binding_power(), (60, 61));
    assert_eq!(TokenKind::Ne.binding_power(), (60, 61));
    assert_eq!(TokenKind::Lt.binding_power(), (70, 71));
    assert_eq!(TokenKind::KwIn.binding_power(), (70, 71));
    assert_eq!(TokenKind::Pipe.binding_power(), (80, 81));
    assert_eq!(TokenKind::Caret.binding_power(), (90, 91));
    assert_eq!(TokenKind::Amp.binding_power(), (100, 101));
    assert_eq!(TokenKind::Shl.binding_power(), (110, 111));
    assert_eq!(TokenKind::Shr.binding_power(), (110, 111));
    assert_eq!(TokenKind::DotDot.binding_power(), (120, 120));
    assert_eq!(TokenKind::DotDotEq.binding_power(), (120, 120));
    assert_eq!(TokenKind::Plus.binding_power(), (130, 131));
    assert_eq!(TokenKind::Minus.binding_power(), (130, 131));
    assert_eq!(TokenKind::Star.binding_power(), (140, 141));
    assert_eq!(TokenKind::Slash.binding_power(), (140, 141));
    assert_eq!(TokenKind::Percent.binding_power(), (140, 141));
    assert_eq!(TokenKind::StarStar.binding_power(), (150, 149));
    assert_eq!(TokenKind::LParen.binding_power(), (170, 171));
    assert_eq!(TokenKind::LBracket.binding_power(), (170, 171));
    assert_eq!(TokenKind::Dot.binding_power(), (170, 171));
    assert_eq!(TokenKind::Colon.binding_power(), (170, 171));
    assert_eq!(TokenKind::KwNot.prefix_binding_power(), 160);
    assert_eq!(TokenKind::Minus.prefix_binding_power(), 160);
    assert_eq!(TokenKind::Tilde.prefix_binding_power(), 160);
    assert_eq!(TokenKind::Hash.prefix_binding_power(), 160);
    assert_eq!(TokenKind::KwYield.prefix_binding_power(), 160);
    assert_eq!(TokenKind::Plus.prefix_binding_power(), 0);

    match parse_expression("1 + 2 * 3").kind {
        ExprKind::Binary {
            op: BinaryOp::Add,
            left,
            right,
        } => {
            assert!(matches!(left.kind, ExprKind::Literal(Literal::Int(1))));
            assert!(matches!(
                right.kind,
                ExprKind::Binary {
                    op: BinaryOp::Mul,
                    ..
                }
            ));
        }
        _ => panic!("expected additive/multiplicative precedence"),
    }

    match parse_expression("2 ** 3 ** 2").kind {
        ExprKind::Binary {
            op: BinaryOp::Pow,
            left,
            right,
        } => {
            assert!(matches!(left.kind, ExprKind::Literal(Literal::Int(2))));
            match right.kind {
                ExprKind::Binary {
                    op: BinaryOp::Pow, ..
                } => {}
                _ => panic!("expected right-associative power"),
            }
        }
        _ => panic!("expected power expression"),
    }

    match parse_expression("a ?? b ?? c").kind {
        ExprKind::Binary {
            op: BinaryOp::NullCoalesce,
            left,
            right,
        } => {
            assert!(matches!(&left.kind, ExprKind::Ident(name) if name == "a"));
            match right.kind {
                ExprKind::Binary {
                    op: BinaryOp::NullCoalesce,
                    ..
                } => {}
                _ => panic!("expected right-associative null coalescing"),
            }
        }
        _ => panic!("expected null coalescing"),
    }

    match parse_expression("a ? b : c ? d : e").kind {
        ExprKind::Ternary {
            condition,
            then_expr,
            else_expr,
        } => {
            assert!(matches!(&condition.kind, ExprKind::Ident(name) if name == "a"));
            assert!(matches!(&then_expr.kind, ExprKind::Ident(name) if name == "b"));
            match else_expr.kind {
                ExprKind::Ternary { .. } => {}
                _ => panic!("expected right-associative ternary"),
            }
        }
        _ => panic!("expected ternary expression"),
    }

    match parse_expression("a or b and c").kind {
        ExprKind::Binary {
            op: BinaryOp::Or,
            left,
            right,
        } => {
            assert!(matches!(&left.kind, ExprKind::Ident(name) if name == "a"));
            assert!(matches!(
                right.kind,
                ExprKind::Binary {
                    op: BinaryOp::And,
                    ..
                }
            ));
        }
        _ => panic!("expected boolean precedence"),
    }

    match parse_expression("a | b ^ c & d << e + f * g ** h").kind {
        ExprKind::Binary {
            op: BinaryOp::BitOr,
            ..
        } => {}
        _ => panic!("expected bitwise-or at the root"),
    }

    match parse_expression("a == b and c != d").kind {
        ExprKind::Binary {
            op: BinaryOp::And, ..
        } => {}
        _ => panic!("expected equality inside logical and"),
    }

    match parse_expression("a << b + c").kind {
        ExprKind::Binary {
            op: BinaryOp::Shl, ..
        } => {}
        _ => panic!("expected shift outside additive"),
    }

    match parse_expression("a + b << c").kind {
        ExprKind::Binary {
            op: BinaryOp::Shl,
            left,
            ..
        } => {
            assert!(matches!(
                left.kind,
                ExprKind::Binary {
                    op: BinaryOp::Add,
                    ..
                }
            ));
        }
        _ => panic!("expected additive inside shift"),
    }

    match parse_for_iterable_expression("a..b+1").kind {
        ExprKind::Range {
            inclusive,
            step,
            end,
            ..
        } => {
            assert!(!inclusive);
            assert!(step.is_none());
            assert!(matches!(
                end.kind,
                ExprKind::Binary {
                    op: BinaryOp::Add,
                    ..
                }
            ));
        }
        _ => panic!("expected range"),
    }

    match parse_for_iterable_expression("0..=5:2").kind {
        ExprKind::Range {
            inclusive, step, ..
        } => {
            assert!(inclusive);
            assert!(matches!(
                step.as_deref().map(|expr| &expr.kind),
                Some(ExprKind::Literal(Literal::Int(2)))
            ));
        }
        _ => panic!("expected inclusive range with step"),
    }

    match parse_for_iterable_expression("a+b..c").kind {
        ExprKind::Range { start, .. } => {
            assert!(matches!(
                start.kind,
                ExprKind::Binary {
                    op: BinaryOp::Add,
                    ..
                }
            ));
        }
        _ => panic!("expected range with additive start"),
    }

    match parse_expression("cond ? a : b()").kind {
        ExprKind::Ternary { else_expr, .. } => {
            assert!(matches!(else_expr.kind, ExprKind::Call { .. }));
        }
        _ => panic!("expected ternary with call in else branch"),
    }

    match parse_expression("cond ? obj:m() : b").kind {
        ExprKind::Ternary { then_expr, .. } => {
            assert!(matches!(then_expr.kind, ExprKind::MethodCall { .. }));
        }
        _ => panic!("expected ternary with method call in then branch"),
    }

    match parse_expression("-a ** b").kind {
        ExprKind::Binary {
            op: BinaryOp::Pow,
            left,
            ..
        } => {
            assert!(matches!(
                left.kind,
                ExprKind::Unary {
                    op: UnaryOp::Neg,
                    ..
                }
            ));
        }
        _ => panic!("expected unary before power"),
    }

    match parse_expression("not a and b").kind {
        ExprKind::Binary {
            op: BinaryOp::And,
            left,
            ..
        } => {
            assert!(matches!(
                left.kind,
                ExprKind::Unary {
                    op: UnaryOp::Not,
                    ..
                }
            ));
        }
        _ => panic!("expected unary before logical and"),
    }

    match parse_expression("#items").kind {
        ExprKind::Unary {
            op: UnaryOp::Len, ..
        } => {}
        _ => panic!("expected length unary"),
    }

    match parse_expression("-a.b").kind {
        ExprKind::Unary {
            op: UnaryOp::Neg,
            expr,
        } => {
            assert!(matches!(expr.kind, ExprKind::Field { .. }));
        }
        _ => panic!("expected postfix inside unary"),
    }

    match parse_expression("a ** b.c").kind {
        ExprKind::Binary {
            op: BinaryOp::Pow,
            right,
            ..
        } => {
            assert!(matches!(right.kind, ExprKind::Field { .. }));
        }
        _ => panic!("expected postfix inside power"),
    }

    match parse_expression("f(1, 2)[0]").kind {
        ExprKind::Index { object, .. } => {
            assert!(matches!(object.kind, ExprKind::Call { .. }));
        }
        _ => panic!("expected index after call"),
    }

    match parse_expression("a + f(1)").kind {
        ExprKind::Binary {
            op: BinaryOp::Add,
            right,
            ..
        } => {
            assert!(matches!(right.kind, ExprKind::Call { .. }));
        }
        _ => panic!("expected call inside additive"),
    }

    let error = parse_module("let x = a = 1").unwrap_err();
    assert_eq!(error.status, ElaraStatus::ErrSyntax);

    let error = parse_module("f(x = 1)").unwrap_err();
    assert_eq!(error.status, ElaraStatus::ErrSyntax);

    let error = parse_module("let x = (a = 1)").unwrap_err();
    assert_eq!(error.status, ElaraStatus::ErrSyntax);
}

#[test]
fn parser_handles_newline_and_semicolon_statement_terminators_and_block_values() {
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

#[test]
fn parser_disambiguates_brace_block_map_literal_and_match_arm_blocks() {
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

#[test]
fn parser_rejects_ranges_outside_for_headers_and_invalid_assignment_positions() {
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
