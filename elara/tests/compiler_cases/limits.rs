use crate::common::*;

use elara::ast::Span;
use elara::compiler::{ELARA_MAX_CONSTANTS, ELARA_MAX_LOCALS, ProtoBuilder, UpvalDesc};
use elara::status::ElaraStatus;
use elara::value::Value;

pub fn compiler_reports_register_local_upvalue_constant_and_type_errors() {
    let mut register_source = String::from("fn register_limit() {\n");
    for index in 0..ELARA_MAX_LOCALS {
        register_source.push_str(&format!("let value_{index} = 0\n"));
    }
    for _ in 0..60 {
        register_source.push_str("defer { 1 }\n");
    }
    register_source.push_str("}\n");
    let register_error = compile_source(&register_source).expect_err("register limit must fail");
    assert_eq!(register_error.status, ElaraStatus::ErrSyntax);
    assert_eq!(register_error.message, "Register limit exceeded (max 255)");

    let mut local_source = String::from("fn local_limit() {\n");
    for index in 0..=ELARA_MAX_LOCALS {
        local_source.push_str(&format!("let value_{index} = 0\n"));
    }
    local_source.push_str("}\n");
    let local_error = compile_source(&local_source).expect_err("local limit must fail");
    assert_eq!(local_error.status, ElaraStatus::ErrSyntax);
    assert_eq!(local_error.message, "Too many locals (max 200)");

    let span = Span {
        start: 0,
        end: 0,
        line: 1,
        column: 1,
    };
    let mut upvalues = ProtoBuilder::new("upvalues");
    for index in 0..255u16 {
        upvalues
            .add_upvalue(
                UpvalDesc {
                    index: index as u8,
                    is_local: 1,
                    is_const: 0,
                    reserved: 0,
                },
                span,
            )
            .expect("upvalue within limit");
    }
    let upvalue_error = upvalues
        .add_upvalue(
            UpvalDesc {
                index: 255,
                is_local: 0,
                is_const: 0,
                reserved: 0,
            },
            span,
        )
        .expect_err("upvalue limit must fail");
    assert_eq!(upvalue_error.status, ElaraStatus::ErrSyntax);
    assert_eq!(upvalue_error.message, "Too many upvalues (max 255)");

    let mut constants = ProtoBuilder::new("constants");
    for value in 0..ELARA_MAX_CONSTANTS {
        constants
            .add_constant(Value::from_i48(value as i64), span)
            .expect("constant within limit");
    }
    let constant_error = constants
        .add_constant(Value::from_i48(999_999), span)
        .expect_err("constant limit must fail");
    assert_eq!(constant_error.status, ElaraStatus::ErrSyntax);
    assert_eq!(constant_error.message, "Constant pool overflow (max 65535)");

    let type_error =
        compile_source("let value: int = \"bad\"\n").expect_err("static type mismatch must fail");
    assert_eq!(type_error.status, ElaraStatus::ErrType);
    assert_eq!(
        type_error.message,
        "Type mismatch: expected int, got string"
    );
    assert_eq!(type_error.line, 1);
    assert!(type_error.column > 0);
}
