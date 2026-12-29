use std::collections::BTreeMap;

use crate::ast::Span;

use super::opcode::{
    Instruction, OP_CLOSE, OP_FORIN, OP_FORLOOP, OP_FORPREP, OP_JMP, OP_LOADBOOL, OP_LOADI,
    OP_LOADNIL, OP_MOVE, OP_NOP, OP_RETURN, OP_TAILCALL, OP_TEST,
};
use super::proto::{
    ObjProto, PROTO_FLAG_METHOD, PROTO_FLAG_MODULE, ProtoBuilder, ProtoContext, UpvalDesc,
};
use super::{
    CompileError, CompiledBlockValue, CompiledClose, CompiledElseBranch, CompiledExpr,
    CompiledExprKind, CompiledFunction, CompiledIf, CompiledLoop, CompiledLoopControl,
    CompiledLoopKind, CompiledModule, CompiledReturn, ConstValue, LoopControlKind,
};

const TEMP_REGISTER: u8 = 254;

pub fn emit_control_flow_module(
    compiled: &CompiledModule,
    context: &mut ProtoContext<'_>,
) -> Result<*mut ObjProto, CompileError> {
    let mut builder = ProtoBuilder::new("module");
    builder.flags = PROTO_FLAG_MODULE;
    builder.max_stack_size = compiled.register_count.max(1);
    emit_control_flow(
        &mut builder,
        &compiled.ifs,
        &compiled.loops,
        &compiled.loop_controls,
        &compiled.closes,
        &compiled.returns,
    )?;
    builder.build(context)
}

pub fn emit_control_flow_function(
    compiled: &CompiledModule,
    function: &CompiledFunction,
    context: &mut ProtoContext<'_>,
) -> Result<*mut ObjProto, CompileError> {
    let mut builder = ProtoBuilder::new(&function.name);
    if function.method_type.is_some() {
        builder.flags = PROTO_FLAG_METHOD;
        builder.num_params = function.fixed_params.saturating_add(1);
    } else {
        builder.num_params = function.fixed_params;
    }
    builder.is_vararg = function.variadic;
    builder.max_stack_size = function.register_count.max(1);
    let span = Span {
        start: 0,
        end: 0,
        line: 1,
        column: 1,
    };
    for capture in &function.captures {
        builder.add_upvalue(
            UpvalDesc {
                index: capture.register.unwrap_or(0),
                is_local: 1,
                is_const: 0,
                reserved: 0,
            },
            span,
        )?;
    }
    emit_control_flow(
        &mut builder,
        &function.ifs,
        &function.loops,
        &function.loop_controls,
        &function.closes,
        &function.returns,
    )?;
    let _ = compiled;
    builder.build(context)
}

fn emit_control_flow(
    builder: &mut ProtoBuilder,
    ifs: &[CompiledIf],
    loops: &[CompiledLoop],
    controls: &[CompiledLoopControl],
    closes: &[CompiledClose],
    returns: &[CompiledReturn],
) -> Result<(), CompileError> {
    for if_expr in ifs {
        emit_if(builder, if_expr, TEMP_REGISTER);
    }
    let mut ranges = BTreeMap::new();
    for loop_expr in loops {
        let (start, end) = emit_loop(builder, loop_expr);
        ranges.insert(loop_expr.id, (start, end));
    }
    for control in controls {
        if control.close_register.is_some() || !control.defer_order.is_empty() {
            builder.emit(
                Instruction::make_abc(OP_CLOSE, control.close_register.unwrap_or(0), 0, 0),
                control.span.line,
            );
        }
        let target = ranges
            .get(&control.target_loop)
            .map(|(start, end)| match control.kind {
                LoopControlKind::Break => *end,
                LoopControlKind::Continue => *start,
            })
            .unwrap_or(0);
        let pc = builder.code.len() as u32;
        builder.emit(
            Instruction::make_sj(OP_JMP, target as i32 - (pc as i32 + 1)),
            control.span.line,
        );
    }
    for close in closes {
        builder.emit(
            Instruction::make_abc(OP_CLOSE, close.first_register.unwrap_or(0), 0, 0),
            close.span.line,
        );
    }
    for return_stmt in returns {
        if return_stmt.close_register.is_some() || !return_stmt.defer_order.is_empty() {
            builder.emit(
                Instruction::make_abc(OP_CLOSE, return_stmt.close_register.unwrap_or(0), 0, 0),
                return_stmt.span.line,
            );
        }
        if return_stmt.tail_call
            && let Some(expr) = return_stmt.value.as_ref()
            && matches!(expr.kind, CompiledExprKind::Call)
        {
            emit_expr_load(builder, expr, TEMP_REGISTER);
            builder.emit(
                Instruction::make_abc(OP_TAILCALL, TEMP_REGISTER, 1, 0),
                return_stmt.span.line,
            );
            continue;
        }
        let (register, has_value) = match &return_stmt.value {
            Some(expr) => {
                let target = match &expr.kind {
                    CompiledExprKind::Local {
                        register: Some(register),
                        ..
                    } => *register,
                    _ => TEMP_REGISTER,
                };
                emit_expr_load(builder, expr, target);
                (target, 1)
            }
            None => (0, 0),
        };
        builder.emit(
            Instruction::make_abc(OP_RETURN, register, has_value, 0),
            return_stmt.span.line,
        );
    }
    Ok(())
}

fn emit_if(builder: &mut ProtoBuilder, if_expr: &CompiledIf, result_register: u8) {
    let line = if_expr.condition.span.line;
    emit_expr_load(builder, &if_expr.condition, TEMP_REGISTER);
    builder.emit(Instruction::make_abc(OP_TEST, TEMP_REGISTER, 0, 0), line);
    let false_jump = builder.emit(Instruction::make_sj(OP_JMP, 0), line);
    emit_block_value(builder, &if_expr.then_branch.value, result_register);
    let end_jump = if if_expr.else_branch.is_some() {
        Some(builder.emit(Instruction::make_sj(OP_JMP, 0), line))
    } else {
        None
    };
    let else_start = builder.code.len() as u32;
    patch_jump(builder, false_jump, else_start);
    if let Some(else_branch) = &if_expr.else_branch {
        match else_branch {
            CompiledElseBranch::If(nested) => emit_if(builder, nested, result_register),
            CompiledElseBranch::Block(block) => {
                emit_block_value(builder, &block.value, result_register);
            }
        }
    }
    if let Some(end_jump) = end_jump {
        let end = builder.code.len() as u32;
        patch_jump(builder, end_jump, end);
    }
}

fn emit_block_value(builder: &mut ProtoBuilder, value: &CompiledBlockValue, register: u8) {
    match value {
        CompiledBlockValue::Expr(expr) => emit_expr_load(builder, expr, register),
        CompiledBlockValue::Nil => {
            builder.emit(Instruction::make_abc(OP_LOADNIL, register, 1, 0), 1);
        }
    }
}

pub(super) fn emit_expr_load(builder: &mut ProtoBuilder, expr: &CompiledExpr, register: u8) {
    let line = expr.span.line;
    match &expr.kind {
        CompiledExprKind::Literal(value) | CompiledExprKind::Const(value) => {
            emit_const_load(builder, value, register, line);
        }
        CompiledExprKind::Local {
            register: Some(source),
            ..
        } => {
            if *source != register {
                builder.emit(Instruction::make_abc(OP_MOVE, register, *source, 0), line);
            }
        }
        _ => {
            builder.emit(Instruction::make_abc(OP_LOADNIL, register, 1, 0), line);
        }
    }
}

pub(super) fn emit_const_load(
    builder: &mut ProtoBuilder,
    value: &ConstValue,
    register: u8,
    line: u32,
) {
    match value {
        ConstValue::Nil => {
            builder.emit(Instruction::make_abc(OP_LOADNIL, register, 1, 0), line);
        }
        ConstValue::Bool(value) => {
            builder.emit(
                Instruction::make_abc(OP_LOADBOOL, register, u8::from(*value), 0),
                line,
            );
        }
        ConstValue::Int(value) if (-32767..=32768).contains(value) => {
            builder.emit(
                Instruction::make_asbx(OP_LOADI, register, *value as i32),
                line,
            );
        }
        _ => {
            builder.emit(Instruction::make_abc(OP_LOADNIL, register, 1, 0), line);
        }
    }
}

fn emit_loop(builder: &mut ProtoBuilder, loop_expr: &CompiledLoop) -> (u32, u32) {
    let line = loop_expr.span.line;
    match &loop_expr.kind {
        CompiledLoopKind::While { condition, .. } => {
            let start = builder.code.len() as u32;
            emit_expr_load(builder, condition, TEMP_REGISTER);
            builder.emit(Instruction::make_abc(OP_TEST, TEMP_REGISTER, 0, 0), line);
            let exit_jump = builder.emit(Instruction::make_sj(OP_JMP, 0), line);
            builder.emit(Instruction::make_abc(OP_NOP, 0, 0, 0), line);
            let back = builder.code.len() as u32;
            builder.emit(
                Instruction::make_sj(OP_JMP, start as i32 - (back as i32 + 1)),
                line,
            );
            let end = builder.code.len() as u32;
            patch_jump(builder, exit_jump, end);
            (start, end)
        }
        CompiledLoopKind::Loop => {
            let start = builder.code.len() as u32;
            let back = builder.emit(
                Instruction::make_sj(OP_JMP, start as i32 - (start as i32 + 1)),
                line,
            );
            let end = builder.code.len() as u32;
            let _ = back;
            (start, end)
        }
        CompiledLoopKind::Range { binding, .. } => {
            let start = builder.code.len() as u32;
            let base = binding.register.unwrap_or(0);
            let prep = builder.emit(Instruction::make_asbx(OP_FORPREP, base, 0), line);
            builder.emit(Instruction::make_abc(OP_NOP, 0, 0, 0), line);
            let forloop = builder.emit(Instruction::make_asbx(OP_FORLOOP, base, 0), line);
            let prep_offset = forloop as i32 - prep as i32;
            builder.code[prep as usize] = Instruction::make_asbx(OP_FORPREP, base, prep_offset);
            let loop_offset = (prep as i32 + 1) - (forloop as i32 + 1);
            builder.code[forloop as usize] = Instruction::make_asbx(OP_FORLOOP, base, loop_offset);
            let end = builder.code.len() as u32;
            (start, end)
        }
        CompiledLoopKind::Iterable { bindings, .. } => {
            let start = builder.code.len() as u32;
            let base = match bindings {
                super::CompiledIterableBindings::Single(items) => items
                    .first()
                    .and_then(|binding| binding.register)
                    .unwrap_or(0),
                super::CompiledIterableBindings::KeyValue { key, value } => key
                    .first()
                    .and_then(|binding| binding.register)
                    .or_else(|| value.first().and_then(|binding| binding.register))
                    .unwrap_or(0),
            };
            let forin = builder.emit(Instruction::make_asbx(OP_FORIN, base, 0), line);
            builder.emit(Instruction::make_abc(OP_NOP, 0, 0, 0), line);
            let back = builder.code.len() as u32;
            builder.emit(
                Instruction::make_sj(OP_JMP, start as i32 - (back as i32 + 1)),
                line,
            );
            let end = builder.code.len() as u32;
            let offset = end as i32 - (forin as i32 + 1);
            builder.code[forin as usize] = Instruction::make_asbx(OP_FORIN, base, offset);
            (start, end)
        }
    }
}

fn patch_jump(builder: &mut ProtoBuilder, jump_pc: u32, target_pc: u32) {
    let offset = target_pc as i32 - (jump_pc as i32 + 1);
    let instruction = &mut builder.code[jump_pc as usize];
    *instruction = Instruction::make_sj(instruction.opcode_raw(), offset);
}
