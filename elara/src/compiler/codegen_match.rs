use std::collections::BTreeMap;

use crate::ast::{
    EnumPatternPayload, Literal, MatchArmBody, MatchExpr, Pattern, PatternKind, Span,
};
use crate::types::decl::TypeDeclKind;

use super::codegen::emit_const_load;
use super::codegen_expr::emit_expr_sequence;
use super::interface::ModuleInterface;
use super::opcode::{
    Instruction, OP_EQ, OP_EQI, OP_GETFIELD, OP_GETI, OP_GETTAG, OP_ISTYPE, OP_JMP, OP_LEN,
    OP_LOADNIL, OP_LTI, OP_MOVE, OP_NOP, OP_TEST,
};
use super::proto::{ProtoBuilder, ProtoContext};
use super::{CompileError, ConstValue};

const MATCH_TEMP: u8 = 170;
const PATTERN_TEMP: u8 = 180;
const BINDING_BASE: u8 = 200;

pub fn emit_match_sequence(
    builder: &mut ProtoBuilder,
    context: &mut ProtoContext<'_>,
    interface: &ModuleInterface,
    match_expr: &MatchExpr,
    target_reg: u8,
) -> Result<(), CompileError> {
    emit_expr_sequence(builder, context, interface, &match_expr.subject, target_reg)?;
    let line = match_expr.span.line;
    let mut end_jumps = Vec::new();
    let arm_count = match_expr.arms.len();
    let mut last_failures = Vec::new();
    for (arm_index, arm) in match_expr.arms.iter().enumerate() {
        let mut names = Vec::new();
        collect_pattern_names(&arm.pattern, &mut names);
        let mut bindings = BTreeMap::new();
        for (index, name) in names.iter().enumerate() {
            bindings.insert(name.clone(), BINDING_BASE.saturating_add(index as u8));
        }
        let mut failures = Vec::new();
        let mut pending_moves = Vec::new();
        emit_pattern(
            builder,
            context,
            interface,
            &arm.pattern,
            target_reg,
            &bindings,
            &mut failures,
            &mut pending_moves,
            arm.pattern.span.line,
        )?;
        for (destination, source) in pending_moves {
            if destination != source {
                builder.emit(
                    Instruction::make_abc(OP_MOVE, destination, source, 0),
                    arm.pattern.span.line,
                );
            }
        }
        if let Some(guard) = &arm.guard {
            emit_expr_sequence(builder, context, interface, guard, MATCH_TEMP)?;
            builder.emit(Instruction::make_abc(OP_TEST, MATCH_TEMP, 0, 0), line);
            let jump = builder.emit(Instruction::make_sj(OP_JMP, 0), line);
            failures.push(jump);
        }
        match &arm.body {
            MatchArmBody::Expr(expr) => {
                emit_expr_sequence(builder, context, interface, expr, target_reg)?;
            }
            MatchArmBody::Block(block) => match block.value_expression() {
                Some(expr) => {
                    emit_expr_sequence(builder, context, interface, expr, target_reg)?;
                }
                None => {
                    builder.emit(Instruction::make_abc(OP_LOADNIL, target_reg, 1, 0), line);
                }
            },
        }
        let end_jump = builder.emit(Instruction::make_sj(OP_JMP, 0), line);
        end_jumps.push(end_jump);
        if arm_index + 1 == arm_count {
            last_failures = failures;
        } else {
            let next_arm = builder.code.len() as u32;
            for failure in failures {
                patch_jump(builder, failure, next_arm);
            }
        }
    }
    let error_pc = builder.code.len() as u32;
    builder.emit(Instruction::make_abc(OP_NOP, 0, 0, 0), line);
    for failure in last_failures {
        patch_jump(builder, failure, error_pc);
    }
    let end_pc = builder.code.len() as u32;
    builder.emit(Instruction::make_abc(OP_NOP, 0, 0, 0), line);
    for jump in end_jumps {
        patch_jump(builder, jump, end_pc);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn emit_pattern(
    builder: &mut ProtoBuilder,
    context: &mut ProtoContext<'_>,
    interface: &ModuleInterface,
    pattern: &Pattern,
    subject_reg: u8,
    bindings: &BTreeMap<String, u8>,
    failures: &mut Vec<u32>,
    moves: &mut Vec<(u8, u8)>,
    line: u32,
) -> Result<(), CompileError> {
    match &pattern.kind {
        PatternKind::Wildcard => {}
        PatternKind::Ident { name, .. } => {
            if let Some(destination) = bindings.get(name) {
                moves.push((*destination, subject_reg));
            }
        }
        PatternKind::Literal(literal) => {
            emit_const_load(builder, &literal_const(literal), PATTERN_TEMP, line);
            builder.emit(
                Instruction::make_abc(OP_EQ, 0, subject_reg, PATTERN_TEMP),
                line,
            );
            let jump = builder.emit(Instruction::make_sj(OP_JMP, 0), line);
            failures.push(jump);
        }
        PatternKind::Tuple(elements) => {
            for (index, element) in elements.iter().enumerate() {
                let temporary = PATTERN_TEMP.saturating_add(index as u8).min(250);
                builder.emit(
                    Instruction::make_abc(OP_GETI, temporary, subject_reg, index as u8),
                    line,
                );
                emit_pattern(
                    builder, context, interface, element, temporary, bindings, failures, moves,
                    line,
                )?;
            }
        }
        PatternKind::Array { elements, .. } => {
            let count = u8::try_from(elements.len()).unwrap_or(255);
            builder.emit(
                Instruction::make_abc(OP_LEN, MATCH_TEMP, subject_reg, 0),
                line,
            );
            builder.emit(Instruction::make_abc(OP_LTI, 1, MATCH_TEMP, count), line);
            let jump = builder.emit(Instruction::make_sj(OP_JMP, 0), line);
            failures.push(jump);
            for (index, element) in elements.iter().enumerate() {
                let temporary = PATTERN_TEMP.saturating_add(index as u8).min(250);
                builder.emit(
                    Instruction::make_abc(OP_GETI, temporary, subject_reg, index as u8),
                    line,
                );
                emit_pattern(
                    builder, context, interface, element, temporary, bindings, failures, moves,
                    line,
                )?;
            }
        }
        PatternKind::Struct { name, fields, .. } => {
            let type_key = string_constant(builder, context, name, pattern.span)?;
            builder.emit(Instruction::make_abx(OP_ISTYPE, MATCH_TEMP, type_key), line);
            builder.emit(Instruction::make_abc(OP_TEST, MATCH_TEMP, 0, 0), line);
            let jump = builder.emit(Instruction::make_sj(OP_JMP, 0), line);
            failures.push(jump);
            for (index, field) in fields.iter().enumerate() {
                let key = string_constant(builder, context, &field.name, field.span)?;
                let temporary = PATTERN_TEMP.saturating_add(index as u8).min(250);
                builder.emit(
                    Instruction::make_abc(
                        OP_GETFIELD,
                        temporary,
                        subject_reg,
                        u8::try_from(key).unwrap_or(0),
                    ),
                    line,
                );
                emit_pattern(
                    builder,
                    context,
                    interface,
                    &field.pattern,
                    temporary,
                    bindings,
                    failures,
                    moves,
                    line,
                )?;
            }
        }
        PatternKind::Enum {
            type_name,
            variant,
            payload,
        } => {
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
                Instruction::make_abc(OP_GETTAG, MATCH_TEMP, subject_reg, 0),
                line,
            );
            builder.emit(
                Instruction::make_abc(OP_EQI, 0, MATCH_TEMP, variant_index),
                line,
            );
            let jump = builder.emit(Instruction::make_sj(OP_JMP, 0), line);
            failures.push(jump);
            match payload {
                EnumPatternPayload::Unit => {}
                EnumPatternPayload::Tuple(elements) => {
                    let field_names = interface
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
                                        .collect::<Vec<_>>()
                                }),
                            _ => None,
                        })
                        .unwrap_or_default();
                    for (index, element) in elements.iter().enumerate() {
                        let temporary = PATTERN_TEMP.saturating_add(index as u8).min(250);
                        if let Some(field_name) = field_names.get(index) {
                            let key =
                                string_constant(builder, context, field_name, line_span(line))?;
                            builder.emit(
                                Instruction::make_abc(
                                    OP_GETFIELD,
                                    temporary,
                                    subject_reg,
                                    u8::try_from(key).unwrap_or(0),
                                ),
                                line,
                            );
                        } else {
                            builder.emit(
                                Instruction::make_abc(OP_GETI, temporary, subject_reg, index as u8),
                                line,
                            );
                        }
                        emit_pattern(
                            builder, context, interface, element, temporary, bindings, failures,
                            moves, line,
                        )?;
                    }
                }
                EnumPatternPayload::Struct { fields, .. } => {
                    for (index, field) in fields.iter().enumerate() {
                        let key = string_constant(builder, context, &field.name, field.span)?;
                        let temporary = PATTERN_TEMP.saturating_add(index as u8).min(250);
                        builder.emit(
                            Instruction::make_abc(
                                OP_GETFIELD,
                                temporary,
                                subject_reg,
                                u8::try_from(key).unwrap_or(0),
                            ),
                            line,
                        );
                        emit_pattern(
                            builder,
                            context,
                            interface,
                            &field.pattern,
                            temporary,
                            bindings,
                            failures,
                            moves,
                            line,
                        )?;
                    }
                }
            }
        }
        PatternKind::Or(alternatives) => {
            let mut success_jumps = Vec::new();
            for (index, alternative) in alternatives.iter().enumerate() {
                if index + 1 == alternatives.len() {
                    emit_pattern(
                        builder,
                        context,
                        interface,
                        alternative,
                        subject_reg,
                        bindings,
                        failures,
                        moves,
                        line,
                    )?;
                } else {
                    let mut local_failures = Vec::new();
                    let mut local_moves = Vec::new();
                    emit_pattern(
                        builder,
                        context,
                        interface,
                        alternative,
                        subject_reg,
                        bindings,
                        &mut local_failures,
                        &mut local_moves,
                        line,
                    )?;
                    for (destination, source) in local_moves {
                        if destination != source {
                            builder
                                .emit(Instruction::make_abc(OP_MOVE, destination, source, 0), line);
                        }
                    }
                    let jump = builder.emit(Instruction::make_sj(OP_JMP, 0), line);
                    success_jumps.push(jump);
                    let next = builder.code.len() as u32;
                    for failure in local_failures {
                        patch_jump(builder, failure, next);
                    }
                }
            }
            let success = builder.code.len() as u32;
            for jump in success_jumps {
                patch_jump(builder, jump, success);
            }
        }
    }
    Ok(())
}

fn collect_pattern_names(pattern: &Pattern, names: &mut Vec<String>) {
    match &pattern.kind {
        PatternKind::Ident { name, .. } => names.push(name.clone()),
        PatternKind::Tuple(elements) => {
            for element in elements {
                collect_pattern_names(element, names);
            }
        }
        PatternKind::Array { elements, rest } => {
            for element in elements {
                collect_pattern_names(element, names);
            }
            if let Some(Some(name)) = rest {
                names.push(name.clone());
            }
        }
        PatternKind::Struct { fields, .. } => {
            for field in fields {
                collect_pattern_names(&field.pattern, names);
            }
        }
        PatternKind::Enum { payload, .. } => match payload {
            EnumPatternPayload::Unit => {}
            EnumPatternPayload::Tuple(elements) => {
                for element in elements {
                    collect_pattern_names(element, names);
                }
            }
            EnumPatternPayload::Struct { fields, .. } => {
                for field in fields {
                    collect_pattern_names(&field.pattern, names);
                }
            }
        },
        PatternKind::Or(alternatives) => {
            if let Some(first) = alternatives.first() {
                collect_pattern_names(first, names);
            }
        }
        PatternKind::Wildcard | PatternKind::Literal(_) => {}
    }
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

fn string_constant(
    builder: &mut ProtoBuilder,
    context: &mut ProtoContext<'_>,
    text: &str,
    span: Span,
) -> Result<u16, CompileError> {
    builder.add_constant_value(context, ConstValue::String(text.to_string()), span)
}

fn line_span(line: u32) -> Span {
    Span {
        start: 0,
        end: 0,
        line,
        column: 1,
    }
}

fn patch_jump(builder: &mut ProtoBuilder, jump_pc: u32, target_pc: u32) {
    let offset = target_pc as i32 - (jump_pc as i32 + 1);
    let instruction = &mut builder.code[jump_pc as usize];
    *instruction = Instruction::make_sj(instruction.opcode_raw(), offset);
}
