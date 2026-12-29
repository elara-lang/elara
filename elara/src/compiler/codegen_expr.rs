use crate::ast::{Arg, Expr, ExprKind, Literal, MapKey, Span};
use crate::types::decl::TypeDeclKind;

use super::codegen::{emit_const_load, emit_control_flow_function, emit_expr_load};
use super::interface::ModuleInterface;
use super::opcode::{
    Instruction, OP_ARRAYSPREAD, OP_CALL, OP_CALL_ARR, OP_CLOSURE, OP_LOADK, OP_LOADNIL,
    OP_NEWARRAY, OP_NEWENUM, OP_NEWSTRUCT, OP_NEWTABLE, OP_NEWTUPLE, OP_PCALL, OP_PCALL_ARR,
    OP_SELF, OP_SETFIELD, OP_SETLIST, OP_SETTAB,
};
use super::proto::{ObjProto, PROTO_FLAG_MODULE, ProtoBuilder, ProtoContext};
use super::{CompileError, CompiledCall, CompiledModule, CompiledPcall, ConstValue, PcallKind};

const TEMP: u8 = 253;

fn string_constant(
    builder: &mut ProtoBuilder,
    context: &mut ProtoContext<'_>,
    text: &str,
    span: Span,
) -> Result<u16, CompileError> {
    builder.add_constant_value(context, ConstValue::String(text.to_string()), span)
}

fn literal_const(literal: &Literal) -> ConstValue {
    match literal {
        Literal::Nil => ConstValue::Nil,
        Literal::Bool(value) => ConstValue::Bool(*value),
        Literal::Int(value) => ConstValue::Int(*value),
        Literal::Float(value) => ConstValue::Float(*value),
        Literal::String(bytes) => ConstValue::String(String::from_utf8_lossy(bytes).into_owned()),
    }
}

pub fn emit_expr_sequence(
    builder: &mut ProtoBuilder,
    context: &mut ProtoContext<'_>,
    interface: &ModuleInterface,
    expr: &Expr,
    target_reg: u8,
) -> Result<(), CompileError> {
    let line = expr.span.line;
    match &expr.kind {
        ExprKind::Literal(literal) => {
            emit_const_load(builder, &literal_const(literal), target_reg, line);
        }
        ExprKind::Ident(_) | ExprKind::SelfExpr => {
            builder.emit(Instruction::make_abc(OP_LOADNIL, target_reg, 1, 0), line);
        }
        ExprKind::Tuple(elements) => {
            for (index, element) in elements.iter().enumerate() {
                let register = target_reg.saturating_add(index as u8).min(TEMP);
                emit_expr_sequence(builder, context, interface, element, register)?;
            }
            let count = u8::try_from(elements.len()).unwrap_or(255);
            builder.emit(
                Instruction::make_abc(OP_NEWTUPLE, target_reg, target_reg, count),
                line,
            );
        }
        ExprKind::Array(args) => {
            let capacity = u8::try_from(args.len()).unwrap_or(255);
            builder.emit(
                Instruction::make_abc(OP_NEWARRAY, target_reg, capacity, 0),
                line,
            );
            for arg in args {
                emit_expr_sequence(builder, context, interface, &arg.expr, TEMP)?;
                if arg.spread {
                    builder.emit(
                        Instruction::make_abc(OP_ARRAYSPREAD, target_reg, TEMP, 0),
                        line,
                    );
                } else {
                    builder.emit(Instruction::make_abc(OP_SETLIST, target_reg, 1, TEMP), line);
                }
            }
        }
        ExprKind::Map(entries) => {
            let capacity = u8::try_from(entries.len()).unwrap_or(255);
            builder.emit(
                Instruction::make_abc(OP_NEWTABLE, target_reg, capacity, 0),
                line,
            );
            for entry in entries {
                emit_expr_sequence(builder, context, interface, &entry.value, TEMP)?;
                match &entry.key {
                    MapKey::Ident(name) => {
                        let key = string_constant(builder, context, name, entry.span)?;
                        builder.emit(
                            Instruction::make_abc(
                                OP_SETFIELD,
                                target_reg,
                                u8::try_from(key).unwrap_or(0),
                                TEMP,
                            ),
                            line,
                        );
                    }
                    MapKey::Computed(key_expr) => {
                        emit_expr_sequence(builder, context, interface, key_expr, 252)?;
                        builder.emit(
                            Instruction::make_abc(OP_SETTAB, target_reg, 252, TEMP),
                            line,
                        );
                    }
                }
            }
        }
        ExprKind::StructLiteral { type_name, fields } => {
            let type_key = string_constant(builder, context, type_name, expr.span)?;
            builder.emit(
                Instruction::make_abx(OP_NEWSTRUCT, target_reg, type_key),
                line,
            );
            for field in fields {
                emit_expr_sequence(builder, context, interface, &field.value, TEMP)?;
                let key = string_constant(builder, context, &field.name, field.span)?;
                builder.emit(
                    Instruction::make_abc(
                        OP_SETFIELD,
                        target_reg,
                        u8::try_from(key).unwrap_or(0),
                        TEMP,
                    ),
                    line,
                );
            }
        }
        ExprKind::EnumConstructor {
            type_name,
            variant,
            args,
        } => {
            let type_key = string_constant(builder, context, type_name, expr.span)?;
            let variant_index = interface
                .types
                .get(type_name)
                .and_then(|declaration| match &declaration.kind {
                    TypeDeclKind::Enum(enum_decl) => enum_decl
                        .variants
                        .iter()
                        .position(|candidate| candidate.name == *variant)
                        .map(|index| index as u8),
                    _ => None,
                })
                .unwrap_or(0);
            builder.emit(
                Instruction::make_abc(
                    OP_NEWENUM,
                    target_reg,
                    u8::try_from(type_key).unwrap_or(0),
                    variant_index,
                ),
                line,
            );
            let field_names: Vec<String> = interface
                .types
                .get(type_name)
                .and_then(|declaration| match &declaration.kind {
                    TypeDeclKind::Enum(enum_decl) => enum_decl
                        .variants
                        .iter()
                        .find(|candidate| candidate.name == *variant)
                        .map(|candidate| {
                            candidate
                                .fields
                                .iter()
                                .map(|field| field.name.clone())
                                .collect()
                        }),
                    _ => None,
                })
                .unwrap_or_default();
            for (index, arg) in args.iter().enumerate() {
                emit_expr_sequence(builder, context, interface, &arg.expr, TEMP)?;
                let name = field_names
                    .get(index)
                    .cloned()
                    .unwrap_or_else(|| index.to_string());
                let key = string_constant(builder, context, &name, arg.span)?;
                builder.emit(
                    Instruction::make_abc(
                        OP_SETFIELD,
                        target_reg,
                        u8::try_from(key).unwrap_or(0),
                        TEMP,
                    ),
                    line,
                );
            }
        }
        ExprKind::Call { callee, args } => {
            emit_expr_sequence(builder, context, interface, callee, target_reg)?;
            emit_ast_call_args(builder, context, interface, args, target_reg, line)?;
        }
        ExprKind::MethodCall { object, name, args } => {
            emit_expr_sequence(builder, context, interface, object, target_reg)?;
            let name_key = string_constant(builder, context, name, expr.span)?;
            builder.emit(
                Instruction::make_abc(
                    OP_SELF,
                    target_reg,
                    target_reg,
                    u8::try_from(name_key).unwrap_or(0),
                ),
                line,
            );
            let has_spread = args.iter().any(|arg| arg.spread) || args.len() > 252;
            if has_spread {
                let array_reg = target_reg.saturating_add(2);
                builder.emit(Instruction::make_abc(OP_NEWARRAY, array_reg, 0, 0), line);
                for arg in args {
                    emit_expr_sequence(builder, context, interface, &arg.expr, TEMP)?;
                    if arg.spread {
                        builder.emit(
                            Instruction::make_abc(OP_ARRAYSPREAD, array_reg, TEMP, 0),
                            line,
                        );
                    } else {
                        builder.emit(Instruction::make_abc(OP_SETLIST, array_reg, 1, TEMP), line);
                    }
                }
                builder.emit(
                    Instruction::make_abc(OP_CALL_ARR, target_reg, array_reg, 1),
                    line,
                );
            } else {
                for (index, arg) in args.iter().enumerate() {
                    let register = target_reg
                        .saturating_add(2)
                        .saturating_add(index as u8)
                        .min(TEMP);
                    emit_expr_sequence(builder, context, interface, &arg.expr, register)?;
                }
                let arg_count = u8::try_from(args.len().saturating_add(2)).unwrap_or(255);
                builder.emit(
                    Instruction::make_abc(OP_CALL, target_reg, arg_count, 1),
                    line,
                );
            }
        }
        _ => {
            builder.emit(Instruction::make_abc(OP_LOADNIL, target_reg, 1, 0), line);
        }
    }
    Ok(())
}

fn emit_ast_call_args(
    builder: &mut ProtoBuilder,
    context: &mut ProtoContext<'_>,
    interface: &ModuleInterface,
    args: &[Arg],
    target_reg: u8,
    line: u32,
) -> Result<(), CompileError> {
    let has_spread = args.iter().any(|arg| arg.spread) || args.len() > 254;
    if has_spread {
        let array_reg = target_reg.saturating_add(1);
        builder.emit(Instruction::make_abc(OP_NEWARRAY, array_reg, 0, 0), line);
        for arg in args {
            emit_expr_sequence(builder, context, interface, &arg.expr, TEMP)?;
            if arg.spread {
                builder.emit(
                    Instruction::make_abc(OP_ARRAYSPREAD, array_reg, TEMP, 0),
                    line,
                );
            } else {
                builder.emit(Instruction::make_abc(OP_SETLIST, array_reg, 1, TEMP), line);
            }
        }
        builder.emit(
            Instruction::make_abc(OP_CALL_ARR, target_reg, array_reg, 1),
            line,
        );
    } else {
        for (index, arg) in args.iter().enumerate() {
            let register = target_reg
                .saturating_add(1)
                .saturating_add(index as u8)
                .min(TEMP);
            emit_expr_sequence(builder, context, interface, &arg.expr, register)?;
        }
        let arg_count = u8::try_from(args.len().saturating_add(1)).unwrap_or(255);
        builder.emit(
            Instruction::make_abc(OP_CALL, target_reg, arg_count, 1),
            line,
        );
    }
    Ok(())
}

pub fn emit_call_sequence(builder: &mut ProtoBuilder, call: &CompiledCall, base_reg: u8) {
    let line = call.callee.span.line;
    let has_spread = call.arguments.iter().any(|arg| arg.spread) || call.arguments.len() > 254;
    if has_spread {
        let array_reg = base_reg.saturating_add(1);
        builder.emit(Instruction::make_abc(OP_NEWARRAY, array_reg, 0, 0), line);
        for arg in &call.arguments {
            emit_expr_load(builder, &arg.expr, TEMP);
            if arg.spread {
                builder.emit(
                    Instruction::make_abc(OP_ARRAYSPREAD, array_reg, TEMP, 0),
                    line,
                );
            } else {
                builder.emit(Instruction::make_abc(OP_SETLIST, array_reg, 1, TEMP), line);
            }
        }
        builder.emit(
            Instruction::make_abc(OP_CALL_ARR, base_reg, array_reg, 1),
            line,
        );
    } else {
        emit_expr_load(builder, &call.callee, base_reg);
        for (index, arg) in call.arguments.iter().enumerate() {
            let register = base_reg
                .saturating_add(1)
                .saturating_add(index as u8)
                .min(TEMP);
            emit_expr_load(builder, &arg.expr, register);
        }
        let arg_count = u8::try_from(call.arguments.len().saturating_add(1)).unwrap_or(255);
        builder.emit(Instruction::make_abc(OP_CALL, base_reg, arg_count, 1), line);
    }
}

pub fn emit_pcall_sequence(builder: &mut ProtoBuilder, pcall: &CompiledPcall, base_reg: u8) {
    let line = pcall.span.line;
    match &pcall.callee {
        Some(callee) => emit_expr_load(builder, callee, base_reg),
        None => {
            builder.emit(Instruction::make_abc(OP_LOADNIL, base_reg, 1, 0), line);
        }
    }
    let array_form =
        pcall.kind == PcallKind::PcallArr || pcall.arguments.iter().any(|arg| arg.spread);
    if array_form {
        let array_reg = base_reg.saturating_add(1);
        builder.emit(Instruction::make_abc(OP_NEWARRAY, array_reg, 0, 0), line);
        for arg in &pcall.arguments {
            emit_expr_load(builder, &arg.expr, TEMP);
            if arg.spread {
                builder.emit(
                    Instruction::make_abc(OP_ARRAYSPREAD, array_reg, TEMP, 0),
                    line,
                );
            } else {
                builder.emit(Instruction::make_abc(OP_SETLIST, array_reg, 1, TEMP), line);
            }
        }
        builder.emit(
            Instruction::make_abc(OP_PCALL_ARR, base_reg, array_reg, 0),
            line,
        );
    } else {
        for (index, arg) in pcall.arguments.iter().enumerate() {
            let register = base_reg
                .saturating_add(1)
                .saturating_add(index as u8)
                .min(TEMP);
            emit_expr_load(builder, &arg.expr, register);
        }
        let arg_count = u8::try_from(pcall.arguments.len().saturating_add(1)).unwrap_or(255);
        builder.emit(
            Instruction::make_abc(OP_PCALL, base_reg, arg_count, 0),
            line,
        );
    }
}

pub fn emit_function_sequences(
    compiled: &CompiledModule,
    context: &mut ProtoContext<'_>,
) -> Result<*mut ObjProto, CompileError> {
    let mut builder = ProtoBuilder::new("module");
    builder.flags = PROTO_FLAG_MODULE;
    builder.max_stack_size = compiled.register_count.max(1);
    let span = Span {
        start: 0,
        end: 0,
        line: 1,
        column: 1,
    };
    let mut next_register = 1u8;
    for function in &compiled.functions {
        let child = emit_control_flow_function(compiled, function, context)?;
        let child_index = builder.add_child_proto(child, span)?;
        let closure_register = next_register;
        next_register = next_register.saturating_add(1).min(TEMP);
        builder.emit(
            Instruction::make_abx(OP_CLOSURE, closure_register, child_index),
            1,
        );
        if let Some(method_type) = &function.method_type {
            let type_key = string_constant(&mut builder, context, method_type, span)?;
            let method_key = string_constant(&mut builder, context, &function.name, span)?;
            let type_register = 252u8;
            builder.emit(Instruction::make_abx(OP_LOADK, type_register, type_key), 1);
            builder.emit(
                Instruction::make_abc(
                    OP_SETFIELD,
                    type_register,
                    u8::try_from(method_key).unwrap_or(0),
                    closure_register,
                ),
                1,
            );
        }
    }
    builder.build(context)
}
