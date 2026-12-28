#![allow(dead_code)]

use elara::ast::{Expr, Module, StmtKind};
use elara::parser::parse_module;

pub fn parse_ok(source: &str) -> Module {
    parse_module(source).unwrap_or_else(|error| panic!("parse failed: {}", error.message))
}

pub fn parse_expression(source: &str) -> Expr {
    let module = parse_ok(&format!("let value = {source}\n"));
    match &module.statements[0].kind {
        StmtKind::Var(var) => var.init.clone().expect("initializer"),
        _ => panic!("expected let"),
    }
}

pub fn parse_for_iterable_expression(source: &str) -> Expr {
    let module = parse_ok(&format!("for item in {source} {{}}\n"));
    match &module.statements[0].kind {
        StmtKind::For(for_stmt) => (*for_stmt.iterable).clone(),
        _ => panic!("expected for"),
    }
}
