use crate::ast::{Arg, BinaryOp, Expr, ExprKind, InterpPart, Literal, MapKey, Span, UnaryOp};
use crate::types::decl::TypeDeclKind;

use super::codegen::{emit_control_flow_function, emit_expr_load};
use super::folding::fold_constant_expr;
use super::interface::ModuleInterface;
use super::opcode::{
    Instruction, OP_ADD, OP_ARRAYSPREAD, OP_BAND, OP_BNOT, OP_BOR, OP_BXOR, OP_CALL, OP_CALL_ARR,
    OP_CLOSURE, OP_COALESCE, OP_CONCAT_N, OP_DIV, OP_EQ, OP_GETFIELD, OP_GETTAB, OP_IN, OP_JMP,
    OP_LE, OP_LEN, OP_LOADBOOL, OP_LOADI, OP_LOADK, OP_LOADNIL, OP_LT, OP_MOD, OP_MUL, OP_NEWARRAY,
    OP_NEWENUM, OP_NEWSTRUCT, OP_NEWTABLE, OP_NEWTUPLE, OP_NOT, OP_PCALL, OP_PCALL_ARR, OP_POW,
    OP_SELF, OP_SETFIELD, OP_SETLIST, OP_SETTAB, OP_SHL, OP_SHR, OP_SUB, OP_TEST, OP_UNM,
};
use super::proto::{ObjProto, PROTO_FLAG_MODULE, ProtoBuilder, ProtoContext};
use super::{CompileError, CompiledCall, CompiledModule, CompiledPcall, ConstValue, PcallKind};

const TEMP: u8 = 253;
const RK_TEMP: u8 = 100;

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

pub(super) fn emit_const_value(
    builder: &mut ProtoBuilder,
    context: &mut ProtoContext<'_>,
    value: &ConstValue,
    target_reg: u8,
    line: u32,
) -> Result<(), CompileError> {
    match value {
        ConstValue::Nil => {
            builder.emit(Instruction::make_abc(OP_LOADNIL, target_reg, 1, 0), line);
        }
        ConstValue::Bool(value) => {
            builder.emit(
                Instruction::make_abc(OP_LOADBOOL, target_reg, u8::from(*value), 0),
                line,
            );
        }
        ConstValue::Int(value) if (-32767..=32768).contains(value) => {
            builder.emit(
                Instruction::make_asbx(OP_LOADI, target_reg, *value as i32),
                line,
            );
        }
        _ => {
            let index = builder.add_constant_value(
                context,
                value.clone(),
                Span {
                    start: 0,
                    end: 0,
                    line,
                    column: 1,
                },
            )?;
            builder.emit(Instruction::make_abx(OP_LOADK, target_reg, index), line);
        }
    }
    Ok(())
}

fn patch_jump(builder: &mut ProtoBuilder, index: u32, target: u32) {
    let offset = target as i32 - (index as i32 + 1);
    let instruction = &mut builder.code[index as usize];
    *instruction = Instruction::make_sj(instruction.opcode_raw(), offset);
}

fn emit_block_value(
    builder: &mut ProtoBuilder,
    context: &mut ProtoContext<'_>,
    interface: &ModuleInterface,
    block: &crate::ast::Block,
    target_reg: u8,
    line: u32,
) -> Result<(), CompileError> {
    match block.value_expression() {
        Some(expr) => emit_expr_sequence(builder, context, interface, expr, target_reg),
        None => {
            builder.emit(Instruction::make_abc(OP_LOADNIL, target_reg, 1, 0), line);
            Ok(())
        }
    }
}

fn emit_if_expression(
    builder: &mut ProtoBuilder,
    context: &mut ProtoContext<'_>,
    interface: &ModuleInterface,
    if_expr: &crate::ast::IfExpr,
    target_reg: u8,
) -> Result<(), CompileError> {
    let line = if_expr.span.line;
    if let Some(value) = fold_constant_expr(&if_expr.condition) {
        if value.is_truthy() {
            return emit_block_value(
                builder,
                context,
                interface,
                &if_expr.then_block,
                target_reg,
                line,
            );
        }
        return match &if_expr.else_branch {
            Some(branch) => match branch.as_ref() {
                crate::ast::ElseBranch::If(nested) => {
                    emit_if_expression(builder, context, interface, nested, target_reg)
                }
                crate::ast::ElseBranch::Block(block) => {
                    emit_block_value(builder, context, interface, block, target_reg, line)
                }
            },
            None => {
                builder.emit(Instruction::make_abc(OP_LOADNIL, target_reg, 1, 0), line);
                Ok(())
            }
        };
    }
    emit_expr_sequence(builder, context, interface, &if_expr.condition, target_reg)?;
    builder.emit(Instruction::make_abc(OP_TEST, target_reg, 0, 0), line);
    let false_jump = builder.emit(Instruction::make_sj(OP_JMP, 0), line);
    emit_block_value(
        builder,
        context,
        interface,
        &if_expr.then_block,
        target_reg,
        line,
    )?;
    let end_jump = builder.emit(Instruction::make_sj(OP_JMP, 0), line);
    let false_start = builder.code.len() as u32;
    patch_jump(builder, false_jump, false_start);
    match &if_expr.else_branch {
        Some(branch) => match branch.as_ref() {
            crate::ast::ElseBranch::If(nested) => {
                emit_if_expression(builder, context, interface, nested, target_reg)?;
            }
            crate::ast::ElseBranch::Block(block) => {
                emit_block_value(builder, context, interface, block, target_reg, line)?;
            }
        },
        None => {
            builder.emit(Instruction::make_abc(OP_LOADNIL, target_reg, 1, 0), line);
        }
    }
    let end = builder.code.len() as u32;
    patch_jump(builder, end_jump, end);
    Ok(())
}

fn emit_comparison(
    builder: &mut ProtoBuilder,
    context: &mut ProtoContext<'_>,
    interface: &ModuleInterface,
    expr: &Expr,
    target_reg: u8,
) -> Result<(), CompileError> {
    let ExprKind::Binary { op, left, right } = &expr.kind else {
        return Ok(());
    };
    let line = expr.span.line;
    let (opcode, expected, swap) = match op {
        BinaryOp::Eq => (OP_EQ, 1, false),
        BinaryOp::Ne => (OP_EQ, 0, false),
        BinaryOp::Lt => (OP_LT, 1, false),
        BinaryOp::Le => (OP_LE, 1, false),
        BinaryOp::Gt => (OP_LT, 1, true),
        BinaryOp::Ge => (OP_LE, 1, true),
        _ => unreachable!(),
    };
    if swap {
        emit_expr_sequence(builder, context, interface, right, target_reg)?;
        emit_expr_sequence(builder, context, interface, left, RK_TEMP)?;
    } else {
        emit_expr_sequence(builder, context, interface, left, target_reg)?;
        emit_expr_sequence(builder, context, interface, right, RK_TEMP)?;
    }
    builder.emit(
        Instruction::make_abc(opcode, expected, target_reg, RK_TEMP),
        line,
    );
    let true_jump = builder.emit(Instruction::make_sj(OP_JMP, 0), line);
    builder.emit(Instruction::make_abc(OP_LOADBOOL, target_reg, 0, 0), line);
    let end_jump = builder.emit(Instruction::make_sj(OP_JMP, 0), line);
    let true_label = builder.code.len() as u32;
    patch_jump(builder, true_jump, true_label);
    builder.emit(Instruction::make_abc(OP_LOADBOOL, target_reg, 1, 0), line);
    let end = builder.code.len() as u32;
    patch_jump(builder, end_jump, end);
    Ok(())
}

pub fn emit_expr_sequence(
    builder: &mut ProtoBuilder,
    context: &mut ProtoContext<'_>,
    interface: &ModuleInterface,
    expr: &Expr,
    target_reg: u8,
) -> Result<(), CompileError> {
    let line = expr.span.line;
    if let Some(value) = fold_constant_expr(expr) {
        return emit_const_value(builder, context, &value, target_reg, line);
    }
    match &expr.kind {
        ExprKind::Literal(literal) => {
            let value = literal_const(literal);
            emit_const_value(builder, context, &value, target_reg, line)?;
        }
        ExprKind::Ident(_) | ExprKind::SelfExpr => {
            builder.emit(Instruction::make_abc(OP_LOADNIL, target_reg, 1, 0), line);
        }
        ExprKind::Unary { op, expr: operand } => {
            emit_expr_sequence(builder, context, interface, operand, target_reg)?;
            let opcode = match op {
                UnaryOp::Neg => OP_UNM,
                UnaryOp::Not => OP_NOT,
                UnaryOp::BitNot => OP_BNOT,
                UnaryOp::Len => OP_LEN,
            };
            builder.emit(
                Instruction::make_abc(opcode, target_reg, target_reg, 0),
                line,
            );
        }
        ExprKind::Binary { op, left, right } => match op {
            BinaryOp::Eq
            | BinaryOp::Ne
            | BinaryOp::Lt
            | BinaryOp::Le
            | BinaryOp::Gt
            | BinaryOp::Ge => {
                emit_comparison(builder, context, interface, expr, target_reg)?;
            }
            BinaryOp::And => {
                emit_expr_sequence(builder, context, interface, left, target_reg)?;
                builder.emit(Instruction::make_abc(OP_TEST, target_reg, 0, 0), line);
                let end_jump = builder.emit(Instruction::make_sj(OP_JMP, 0), line);
                emit_expr_sequence(builder, context, interface, right, target_reg)?;
                let end = builder.code.len() as u32;
                patch_jump(builder, end_jump, end);
            }
            BinaryOp::Or => {
                emit_expr_sequence(builder, context, interface, left, target_reg)?;
                builder.emit(Instruction::make_abc(OP_TEST, target_reg, 0, 1), line);
                let end_jump = builder.emit(Instruction::make_sj(OP_JMP, 0), line);
                emit_expr_sequence(builder, context, interface, right, target_reg)?;
                let end = builder.code.len() as u32;
                patch_jump(builder, end_jump, end);
            }
            BinaryOp::NullCoalesce => {
                emit_expr_sequence(builder, context, interface, left, target_reg)?;
                builder.emit(
                    Instruction::make_abc(OP_COALESCE, target_reg, target_reg, 0),
                    line,
                );
                let end_jump = builder.emit(Instruction::make_sj(OP_JMP, 0), line);
                emit_expr_sequence(builder, context, interface, right, target_reg)?;
                let end = builder.code.len() as u32;
                patch_jump(builder, end_jump, end);
            }
            BinaryOp::In => {
                emit_expr_sequence(builder, context, interface, left, target_reg)?;
                emit_expr_sequence(builder, context, interface, right, RK_TEMP)?;
                builder.emit(
                    Instruction::make_abc(OP_IN, target_reg, target_reg, RK_TEMP),
                    line,
                );
            }
            _ => {
                emit_expr_sequence(builder, context, interface, left, target_reg)?;
                emit_expr_sequence(builder, context, interface, right, RK_TEMP)?;
                let opcode = match op {
                    BinaryOp::Add => OP_ADD,
                    BinaryOp::Sub => OP_SUB,
                    BinaryOp::Mul => OP_MUL,
                    BinaryOp::Div => OP_DIV,
                    BinaryOp::Mod => OP_MOD,
                    BinaryOp::Pow => OP_POW,
                    BinaryOp::BitAnd => OP_BAND,
                    BinaryOp::BitOr => OP_BOR,
                    BinaryOp::BitXor => OP_BXOR,
                    BinaryOp::Shl => OP_SHL,
                    BinaryOp::Shr => OP_SHR,
                    _ => unreachable!(),
                };
                builder.emit(
                    Instruction::make_abc(opcode, target_reg, target_reg, RK_TEMP),
                    line,
                );
            }
        },
        ExprKind::Ternary {
            condition,
            then_expr,
            else_expr,
        } => {
            emit_expr_sequence(builder, context, interface, condition, target_reg)?;
            builder.emit(Instruction::make_abc(OP_TEST, target_reg, 0, 0), line);
            let false_jump = builder.emit(Instruction::make_sj(OP_JMP, 0), line);
            emit_expr_sequence(builder, context, interface, then_expr, target_reg)?;
            let end_jump = builder.emit(Instruction::make_sj(OP_JMP, 0), line);
            let false_start = builder.code.len() as u32;
            patch_jump(builder, false_jump, false_start);
            emit_expr_sequence(builder, context, interface, else_expr, target_reg)?;
            let end = builder.code.len() as u32;
            patch_jump(builder, end_jump, end);
        }
        ExprKind::If(if_expr) => {
            emit_if_expression(builder, context, interface, if_expr, target_reg)?;
        }
        ExprKind::Block(block) => {
            emit_block_value(builder, context, interface, block, target_reg, line)?;
        }
        ExprKind::Field { object, name } => {
            emit_expr_sequence(builder, context, interface, object, target_reg)?;
            let key = string_constant(builder, context, name, expr.span)?;
            builder.emit(
                Instruction::make_abc(
                    OP_GETFIELD,
                    target_reg,
                    target_reg,
                    u8::try_from(key).unwrap_or(0),
                ),
                line,
            );
        }
        ExprKind::Index { object, index } => {
            emit_expr_sequence(builder, context, interface, object, target_reg)?;
            emit_expr_sequence(builder, context, interface, index, RK_TEMP)?;
            builder.emit(
                Instruction::make_abc(OP_GETTAB, target_reg, target_reg, RK_TEMP),
                line,
            );
        }
        ExprKind::InterpString(parts) => {
            if parts.is_empty() {
                let value = ConstValue::String(String::new());
                emit_const_value(builder, context, &value, target_reg, line)?;
            } else {
                let count = u8::try_from(parts.len()).unwrap_or(255);
                for (index, part) in parts.iter().enumerate() {
                    let register = target_reg.saturating_add(index as u8);
                    match part {
                        InterpPart::Literal(bytes) => {
                            let value =
                                ConstValue::String(String::from_utf8_lossy(bytes).into_owned());
                            emit_const_value(builder, context, &value, register, line)?;
                        }
                        InterpPart::Expr(inner) => {
                            emit_expr_sequence(builder, context, interface, inner, register)?;
                        }
                    }
                }
                if count > 1 {
                    builder.emit(
                        Instruction::make_abc(OP_CONCAT_N, target_reg, target_reg, count),
                        line,
                    );
                }
            }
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
    builder.max_stack_size = 255;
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
