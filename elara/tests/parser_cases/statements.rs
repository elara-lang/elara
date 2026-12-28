use crate::common::parse_ok;
use elara::ast::*;
use elara::parser::Parser;
use elara::status::ElaraStatus;

pub fn check_imports_and_exports() {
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
}

pub fn check_declarations() {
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
}

pub fn check_spans_and_errors() {
    let module = parse_ok("\nlet x = 1\n");
    assert_eq!(module.statements[0].span.line, 2);
    assert_eq!(module.statements[0].span.column, 1);
    assert!(module.statements[0].span.start < module.statements[0].span.end);

    let error = Parser::new("let = 1").parse_module().unwrap_err();
    assert_eq!(error.status, ElaraStatus::ErrSyntax);
    assert!(error.message.contains("expected pattern"));
    assert!(error.message.contains("found '='"));
}
