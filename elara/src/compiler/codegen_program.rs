use core::ptr::null_mut;
use std::collections::BTreeMap;

use crate::ast::{
    AssignOp, BinaryOp, Block, DeferBody, ElseBranch, Expr, ExprKind, FnBody, ForBindings, IfExpr,
    InterpPart, Literal, MapKey, MatchArmBody, MatchExpr, Pattern, PatternKind, Span, Stmt,
    StmtKind, UnaryOp, WhileStmt,
};
use crate::compiler::opcode::{
    Instruction, OP_ADD, OP_ARRAYSPREAD, OP_BAND, OP_BNOT, OP_BOR, OP_BXOR, OP_CALL, OP_CLOSE,
    OP_CLOSURE, OP_COALESCE, OP_CONCAT_N, OP_DIV, OP_EQ, OP_EQI, OP_FORIN, OP_FORLOOP, OP_FORPREP,
    OP_GETFIELD, OP_GETI, OP_GETTAB, OP_GETTAG, OP_GETUPVAL, OP_IMPORT, OP_IN, OP_JMP, OP_LE,
    OP_LEN, OP_LOADBOOL, OP_LOADI, OP_LOADK, OP_LOADNIL, OP_LT, OP_LTI, OP_MOD, OP_MOVE, OP_MUL,
    OP_NEWARRAY, OP_NEWENUM, OP_NEWSTRUCT, OP_NEWTABLE, OP_NEWTUPLE, OP_NOT, OP_PCALL, OP_POW,
    OP_RETURN, OP_SELF, OP_SETFIELD, OP_SETLIST, OP_SETTAB, OP_SHL, OP_SHR, OP_SUB, OP_TAILCALL,
    OP_TEST, OP_UNM, OP_YIELD,
};
use crate::compiler::proto::{ObjProto, PROTO_FLAG_METHOD, ProtoBuilder, ProtoContext, UpvalDesc};
use crate::compiler::{CompileError, CompiledModule, ConstValue, ModuleInterface};
use crate::status::ElaraStatus;
use crate::types::decl::TypeDeclKind;
use crate::value::{
    FieldDesc, GcHeader, ObjEnumType, ObjString, ObjStructType, ObjType, Value, VariantDesc,
};

use super::codegen_expr::emit_const_value;
use super::folding::fold_constant_expr;

const PRELUDE_MODULE_KEY: &str = "\u{1f}prelude";

#[derive(Clone)]
enum Slot {
    Reg(u8),
    Const(ConstValue),
}

enum DeferAction {
    Block(Block),
    Close { register: u8, span: Span },
}

struct Scope {
    slots: BTreeMap<String, Slot>,
    defers: Vec<DeferAction>,
}

struct LoopContext {
    continue_target: Option<u32>,
    continue_patches: Vec<u32>,
    break_patches: Vec<u32>,
    break_target: Option<u32>,
}

struct Emitter<'b, 'c, 'd> {
    builder: &'b mut ProtoBuilder,
    context: &'c mut ProtoContext<'d>,
    interface: &'b ModuleInterface,
    compiled: &'b CompiledModule,
    scopes: Vec<Scope>,
    outer: BTreeMap<String, Slot>,
    next_reg: u8,
    max_reg: u8,
    loop_stack: Vec<LoopContext>,
    is_function: bool,
}

impl<'b, 'c, 'd> Emitter<'b, 'c, 'd> {
    fn new(
        builder: &'b mut ProtoBuilder,
        context: &'c mut ProtoContext<'d>,
        interface: &'b ModuleInterface,
        compiled: &'b CompiledModule,
        start_reg: u8,
        is_function: bool,
    ) -> Self {
        Self {
            builder,
            context,
            interface,
            compiled,
            scopes: vec![Scope {
                slots: BTreeMap::new(),
                defers: Vec::new(),
            }],
            outer: BTreeMap::new(),
            next_reg: start_reg.max(1),
            max_reg: start_reg.max(1),
            loop_stack: Vec::new(),
            is_function,
        }
    }

    fn error(&self, message: impl Into<String>, span: Span) -> CompileError {
        CompileError::syntax(message, span)
    }

    fn fresh_reg(&mut self, span: Span) -> Result<u8, CompileError> {
        if self.next_reg >= 251 {
            return Err(self.error("Register limit exceeded (max 255)", span));
        }
        let register = self.next_reg;
        self.next_reg += 1;
        self.max_reg = self.max_reg.max(self.next_reg);
        Ok(register)
    }

    fn reserve(&mut self, through: u8) {
        let next = through.saturating_add(1);
        if next > self.next_reg {
            self.next_reg = next;
        }
        self.max_reg = self.max_reg.max(self.next_reg);
    }

    fn push_scope(&mut self) {
        self.scopes.push(Scope {
            slots: BTreeMap::new(),
            defers: Vec::new(),
        });
    }

    fn pop_scope(&mut self) -> Result<(), CompileError> {
        let scope = self.scopes.pop().unwrap_or(Scope {
            slots: BTreeMap::new(),
            defers: Vec::new(),
        });
        for defer in scope.defers.into_iter().rev() {
            match defer {
                DeferAction::Block(block) => self.emit_block(&block)?,
                DeferAction::Close { register, span } => {
                    self.emit_close_value(register, span)?;
                }
            }
        }
        Ok(())
    }

    fn emit_close_value(&mut self, register: u8, span: Span) -> Result<(), CompileError> {
        let line = span.line;
        let saved = self.next_reg;
        let call_reg = self.fresh_reg(span)?;
        self.load_prelude_field("table", call_reg, span)?;
        let getter_key = self.string_constant("get_metatable", span)?;
        self.builder.emit(
            Instruction::make_abc(
                OP_GETFIELD,
                call_reg,
                call_reg,
                u8::try_from(getter_key).unwrap_or(0),
            ),
            line,
        );
        self.reserve(call_reg.saturating_add(2));
        self.builder.emit(
            Instruction::make_abc(OP_MOVE, call_reg + 1, register, 0),
            line,
        );
        self.builder
            .emit(Instruction::make_abc(OP_CALL, call_reg, 2, 1), line);
        self.builder
            .emit(Instruction::make_abc(OP_TEST, call_reg, 0, 0), line);
        let skip_meta = self.builder.emit(Instruction::make_sj(OP_JMP, 0), line);
        let close_key = self.string_constant("__close", span)?;
        self.builder.emit(
            Instruction::make_abc(
                OP_GETFIELD,
                call_reg,
                call_reg,
                u8::try_from(close_key).unwrap_or(0),
            ),
            line,
        );
        self.builder
            .emit(Instruction::make_abc(OP_TEST, call_reg, 0, 0), line);
        let skip_close = self.builder.emit(Instruction::make_sj(OP_JMP, 0), line);
        self.builder.emit(
            Instruction::make_abc(OP_MOVE, call_reg + 1, register, 0),
            line,
        );
        self.builder
            .emit(Instruction::make_abc(OP_LOADNIL, call_reg + 2, 1, 0), line);
        self.builder
            .emit(Instruction::make_abc(OP_CALL, call_reg, 3, 0), line);
        let end = self.builder.code.len() as u32;
        patch_jump(self.builder, skip_meta, end);
        patch_jump(self.builder, skip_close, end);
        self.next_reg = saved;
        Ok(())
    }

    fn bind_slot(&mut self, name: String, slot: Slot) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.slots.insert(name, slot);
        }
    }

    fn lookup_slot(&self, name: &str) -> Option<Slot> {
        for scope in self.scopes.iter().rev() {
            if let Some(slot) = scope.slots.get(name) {
                return Some(slot.clone());
            }
        }
        None
    }

    fn add_capture(&mut self, _name: &str, register: u8) -> Result<u8, CompileError> {
        let descriptor = UpvalDesc {
            index: register,
            is_local: 1,
            is_const: 0,
            reserved: 0,
        };
        let span = Span {
            start: 0,
            end: 0,
            line: 1,
            column: 1,
        };
        self.builder.add_upvalue(descriptor, span)
    }

    fn string_constant(&mut self, text: &str, span: Span) -> Result<u16, CompileError> {
        self.builder
            .add_constant_value(self.context, ConstValue::String(text.to_string()), span)
    }

    fn type_constant(&mut self, name: &str, span: Span) -> Result<u16, CompileError> {
        let value = ensure_type_descriptor(self.context, self.interface, name, span)?;
        self.builder.add_constant(value, span)
    }

    fn enum_variant_index(&self, type_name: &str, variant: &str) -> Option<u8> {
        self.interface
            .types
            .get(type_name)
            .and_then(|declaration| match &declaration.kind {
                TypeDeclKind::Enum(enum_decl) => enum_decl
                    .variants
                    .iter()
                    .position(|candidate| candidate.name == variant)
                    .and_then(|index| u8::try_from(index).ok()),
                _ => None,
            })
    }

    fn enum_variant_fields(&self, type_name: &str, variant: &str) -> Vec<String> {
        self.interface
            .types
            .get(type_name)
            .and_then(|declaration| match &declaration.kind {
                TypeDeclKind::Enum(enum_decl) => enum_decl
                    .variants
                    .iter()
                    .find(|candidate| candidate.name == variant)
                    .map(|candidate| {
                        candidate
                            .fields
                            .iter()
                            .map(|field| field.name.clone())
                            .collect()
                    }),
                _ => None,
            })
            .unwrap_or_default()
    }

    fn register_declared_type_methods(&mut self) -> Result<(), CompileError> {
        let mut type_names = Vec::new();
        if let Some(module) = self.compiled.module_ast.as_ref() {
            for statement in &module.statements {
                let method_type = match &statement.kind {
                    StmtKind::Fn(decl) => decl.method_type.clone(),
                    StmtKind::Export(export) => match &export.item {
                        crate::ast::ExportItem::Fn(decl) => decl.method_type.clone(),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(name) = method_type
                    && !type_names.contains(&name)
                {
                    type_names.push(name);
                }
            }
        }
        let span = Span {
            start: 0,
            end: 0,
            line: 1,
            column: 1,
        };
        for type_name in type_names {
            let saved = self.next_reg;
            let type_reg = self.fresh_reg(span)?;
            let type_key = self.type_constant(&type_name, span)?;
            self.builder.emit(
                Instruction::make_abx(OP_LOADK, type_reg, type_key),
                span.line,
            );
            self.emit_type_methods(type_reg, &type_name, span)?;
            self.next_reg = saved;
        }
        Ok(())
    }

    fn register_module_type_constants(&mut self) -> Result<(), CompileError> {
        let span = Span {
            start: 0,
            end: 0,
            line: 1,
            column: 1,
        };
        let names: Vec<String> = self
            .interface
            .types
            .iter()
            .filter(|(_, declaration)| {
                matches!(
                    declaration.kind,
                    TypeDeclKind::Struct(_) | TypeDeclKind::Enum(_)
                )
            })
            .map(|(name, _)| name.clone())
            .collect();
        for name in names {
            let _ = self.type_constant(&name, span)?;
        }
        Ok(())
    }

    fn load_prelude_field(
        &mut self,
        field: &str,
        target: u8,
        span: Span,
    ) -> Result<(), CompileError> {
        let prelude_key = self.string_constant(PRELUDE_MODULE_KEY, span)?;
        self.builder.emit(
            Instruction::make_abx(OP_IMPORT, target, prelude_key),
            span.line,
        );
        let field_key = self.string_constant(field, span)?;
        self.builder.emit(
            Instruction::make_abc(
                OP_GETFIELD,
                target,
                target,
                u8::try_from(field_key).unwrap_or(0),
            ),
            span.line,
        );
        Ok(())
    }

    fn emit_ident(&mut self, name: &str, target: u8, span: Span) -> Result<(), CompileError> {
        if let Some(slot) = self.lookup_slot(name) {
            match slot {
                Slot::Reg(register) => {
                    if register != target {
                        self.builder.emit(
                            Instruction::make_abc(OP_MOVE, target, register, 0),
                            span.line,
                        );
                    }
                }
                Slot::Const(value) => {
                    emit_const_value(self.builder, self.context, &value, target, span.line)?
                }
            }
            return Ok(());
        }
        if let Some(slot) = self.outer.get(name).cloned() {
            match slot {
                Slot::Reg(register) => {
                    let upvalue = self.add_capture(name, register)?;
                    self.builder.emit(
                        Instruction::make_abc(OP_GETUPVAL, target, upvalue, 0),
                        span.line,
                    );
                }
                Slot::Const(value) => {
                    emit_const_value(self.builder, self.context, &value, target, span.line)?
                }
            }
            return Ok(());
        }
        self.load_prelude_field(name, target, span)
    }

    fn emit_block(&mut self, block: &Block) -> Result<(), CompileError> {
        let saved_next = self.next_reg;
        self.push_scope();
        for statement in &block.statements {
            let saved = self.next_reg;
            self.emit_statement(statement)?;
            if !matches!(statement.kind, StmtKind::Var(_)) {
                self.next_reg = saved;
            }
        }
        let result = self.pop_scope();
        self.next_reg = saved_next;
        result
    }

    fn emit_block_value(&mut self, block: &Block, target: u8) -> Result<(), CompileError> {
        self.push_scope();
        let statements = &block.statements;
        for statement in statements.iter().take(statements.len().saturating_sub(1)) {
            self.emit_statement(statement)?;
        }
        if let Some(last) = statements.last() {
            match &last.kind {
                StmtKind::Expr(expr_stmt) if !expr_stmt.has_semicolon => {
                    self.emit_expr(&expr_stmt.expr, target)?;
                }
                _ => {
                    self.emit_statement(last)?;
                    self.builder.emit(
                        Instruction::make_abc(OP_LOADNIL, target, 1, 0),
                        block.span.line,
                    );
                }
            }
        } else {
            self.builder.emit(
                Instruction::make_abc(OP_LOADNIL, target, 1, 0),
                block.span.line,
            );
        }
        self.pop_scope()
    }

    fn emit_if(&mut self, if_expr: &IfExpr, target: u8) -> Result<(), CompileError> {
        let line = if_expr.span.line;
        self.emit_expr(&if_expr.condition, target)?;
        self.builder
            .emit(Instruction::make_abc(OP_TEST, target, 0, 0), line);
        let false_jump = self.builder.emit(Instruction::make_sj(OP_JMP, 0), line);
        self.emit_block_value(&if_expr.then_block, target)?;
        let end_jump = self.builder.emit(Instruction::make_sj(OP_JMP, 0), line);
        let false_start = self.builder.code.len() as u32;
        patch_jump(self.builder, false_jump, false_start);
        if let Some(branch) = &if_expr.else_branch {
            match branch.as_ref() {
                ElseBranch::If(nested) => self.emit_if(nested, target)?,
                ElseBranch::Block(block) => self.emit_block_value(block, target)?,
            }
        } else {
            self.builder
                .emit(Instruction::make_abc(OP_LOADNIL, target, 1, 0), line);
        }
        let end = self.builder.code.len() as u32;
        patch_jump(self.builder, end_jump, end);
        Ok(())
    }

    fn emit_expr(&mut self, expr: &Expr, target: u8) -> Result<(), CompileError> {
        let saved = self.next_reg;
        let result = self.emit_expr_inner(expr, target);
        self.next_reg = saved;
        result
    }

    fn emit_expr_inner(&mut self, expr: &Expr, target: u8) -> Result<(), CompileError> {
        let line = expr.span.line;
        if let Some(value) = fold_constant_expr(expr) {
            return emit_const_value(self.builder, self.context, &value, target, line);
        }
        match &expr.kind {
            ExprKind::Literal(literal) => {
                let value = literal_value(literal);
                emit_const_value(self.builder, self.context, &value, target, line)?;
            }
            ExprKind::Ident(name) => self.emit_ident(name, target, expr.span)?,
            ExprKind::SelfExpr => {
                self.builder
                    .emit(Instruction::make_abc(OP_MOVE, target, 0, 0), line);
            }
            ExprKind::Unary { op, expr: operand } => {
                self.emit_expr(operand, target)?;
                let opcode = match op {
                    UnaryOp::Neg => OP_UNM,
                    UnaryOp::Not => OP_NOT,
                    UnaryOp::BitNot => OP_BNOT,
                    UnaryOp::Len => OP_LEN,
                };
                self.builder
                    .emit(Instruction::make_abc(opcode, target, target, 0), line);
            }
            ExprKind::Binary { op, left, right } => {
                self.emit_binary(*op, left, right, target, line)?;
            }
            ExprKind::Ternary {
                condition,
                then_expr,
                else_expr,
            } => {
                self.emit_expr(condition, target)?;
                self.builder
                    .emit(Instruction::make_abc(OP_TEST, target, 0, 0), line);
                let false_jump = self.builder.emit(Instruction::make_sj(OP_JMP, 0), line);
                self.emit_expr(then_expr, target)?;
                let end_jump = self.builder.emit(Instruction::make_sj(OP_JMP, 0), line);
                let false_start = self.builder.code.len() as u32;
                patch_jump(self.builder, false_jump, false_start);
                self.emit_expr(else_expr, target)?;
                let end = self.builder.code.len() as u32;
                patch_jump(self.builder, end_jump, end);
            }
            ExprKind::If(if_expr) => self.emit_if(if_expr, target)?,
            ExprKind::Block(block) => self.emit_block_value(block, target)?,
            ExprKind::Field { object, name } => {
                self.emit_expr(object, target)?;
                let key = self.string_constant(name, expr.span)?;
                self.builder.emit(
                    Instruction::make_abc(
                        OP_GETFIELD,
                        target,
                        target,
                        u8::try_from(key).unwrap_or(0),
                    ),
                    line,
                );
            }
            ExprKind::Index { object, index } => {
                self.emit_expr(object, target)?;
                let key_reg = self.fresh_reg(expr.span)?;
                self.emit_expr(index, key_reg)?;
                self.builder.emit(
                    Instruction::make_abc(OP_GETTAB, target, target, key_reg),
                    line,
                );
            }
            ExprKind::InterpString(parts) => {
                let count = u8::try_from(parts.len()).unwrap_or(251);
                self.reserve(target.saturating_add(count.saturating_sub(1)));
                for (index, part) in parts.iter().enumerate() {
                    let register = target.saturating_add(index as u8);
                    match part {
                        InterpPart::Literal(bytes) => {
                            let value =
                                ConstValue::String(String::from_utf8_lossy(bytes).into_owned());
                            emit_const_value(self.builder, self.context, &value, register, line)?;
                        }
                        InterpPart::Expr(inner) => {
                            let value_reg = self.fresh_reg(span_of(inner))?;
                            self.emit_expr(inner, value_reg)?;
                            let call_base = self.fresh_reg(span_of(inner))?;
                            self.reserve(call_base.saturating_add(1));
                            self.load_prelude_field("tostring", call_base, span_of(inner))?;
                            self.builder.emit(
                                Instruction::make_abc(OP_MOVE, call_base + 1, value_reg, 0),
                                line,
                            );
                            self.builder
                                .emit(Instruction::make_abc(OP_CALL, call_base, 2, 1), line);
                            if register != call_base {
                                self.builder.emit(
                                    Instruction::make_abc(OP_MOVE, register, call_base, 0),
                                    line,
                                );
                            }
                        }
                    }
                }
                if count > 1 {
                    self.builder.emit(
                        Instruction::make_abc(OP_CONCAT_N, target, target, count),
                        line,
                    );
                }
            }
            ExprKind::Tuple(elements) => {
                self.reserve(target.saturating_add(elements.len().saturating_sub(1) as u8));
                for (index, element) in elements.iter().enumerate() {
                    self.emit_expr(element, target.saturating_add(index as u8))?;
                }
                let count = u8::try_from(elements.len()).unwrap_or(251);
                self.builder.emit(
                    Instruction::make_abc(OP_NEWTUPLE, target, target, count),
                    line,
                );
            }
            ExprKind::Array(args) => {
                self.builder
                    .emit(Instruction::make_abc(OP_NEWARRAY, target, 0, 0), line);
                for arg in args {
                    let value_reg = self.fresh_reg(arg.span)?;
                    self.emit_expr(&arg.expr, value_reg)?;
                    if arg.spread {
                        self.builder.emit(
                            Instruction::make_abc(OP_ARRAYSPREAD, target, value_reg, 0),
                            line,
                        );
                    } else {
                        self.builder.emit(
                            Instruction::make_abc(OP_SETLIST, target, 1, value_reg),
                            line,
                        );
                    }
                }
            }
            ExprKind::Map(entries) => {
                self.builder
                    .emit(Instruction::make_abc(OP_NEWTABLE, target, 0, 0), line);
                for entry in entries {
                    let value_reg = self.fresh_reg(entry.span)?;
                    self.emit_expr(&entry.value, value_reg)?;
                    match &entry.key {
                        MapKey::Ident(name) => {
                            let key = self.string_constant(name, entry.span)?;
                            self.builder.emit(
                                Instruction::make_abc(
                                    OP_SETFIELD,
                                    target,
                                    u8::try_from(key).unwrap_or(0),
                                    value_reg,
                                ),
                                line,
                            );
                        }
                        MapKey::Computed(key_expr) => {
                            let key_reg = self.fresh_reg(entry.span)?;
                            self.emit_expr(key_expr, key_reg)?;
                            self.builder.emit(
                                Instruction::make_abc(OP_SETTAB, target, key_reg, value_reg),
                                line,
                            );
                        }
                    }
                }
            }
            ExprKind::EnumConstructor {
                type_name,
                variant,
                args,
            } => {
                let type_key = self.type_constant(type_name, expr.span)?;
                let variant_index = self.enum_variant_index(type_name, variant).unwrap_or(0);
                let type_key_u8 = u8::try_from(type_key)
                    .map_err(|_| self.error("Enum type constant index exceeds 255", expr.span))?;
                if type_key_u8 >= 128 {
                    return Err(self.error("Enum type constant index exceeds 127", expr.span));
                }
                self.builder.emit(
                    Instruction::make_abc(OP_NEWENUM, target, type_key_u8, variant_index),
                    line,
                );
                let field_names = self.enum_variant_fields(type_name, variant);
                for (index, arg) in args.iter().enumerate() {
                    let value_reg = self.fresh_reg(arg.span)?;
                    self.emit_expr(&arg.expr, value_reg)?;
                    let name = field_names
                        .get(index)
                        .cloned()
                        .unwrap_or_else(|| index.to_string());
                    let key = self.string_constant(&name, arg.span)?;
                    self.builder.emit(
                        Instruction::make_abc(
                            OP_SETFIELD,
                            target,
                            u8::try_from(key).unwrap_or(0),
                            value_reg,
                        ),
                        line,
                    );
                }
            }
            ExprKind::StructLiteral { type_name, fields } => {
                let type_key = self.type_constant(type_name, expr.span)?;
                self.builder
                    .emit(Instruction::make_abx(OP_NEWSTRUCT, target, type_key), line);
                for field in fields {
                    let value_reg = self.fresh_reg(field.span)?;
                    self.emit_expr(&field.value, value_reg)?;
                    let key = self.string_constant(&field.name, field.span)?;
                    self.builder.emit(
                        Instruction::make_abc(
                            OP_SETFIELD,
                            target,
                            u8::try_from(key).unwrap_or(0),
                            value_reg,
                        ),
                        line,
                    );
                }
            }
            ExprKind::Call { callee, args } => {
                if let ExprKind::Ident(name) = &callee.kind
                    && name == "pcall"
                {
                    self.emit_pcall(target, args, expr.span)?;
                } else {
                    self.emit_expr(callee, target)?;
                    self.reserve(target.saturating_add(args.len() as u8));
                    for (index, arg) in args.iter().enumerate() {
                        self.emit_expr(
                            &arg.expr,
                            target.saturating_add(1).saturating_add(index as u8),
                        )?;
                    }
                    let count = u8::try_from(args.len().saturating_add(1)).unwrap_or(251);
                    self.builder
                        .emit(Instruction::make_abc(OP_CALL, target, count, 1), line);
                }
            }
            ExprKind::MethodCall { object, name, args } => {
                self.emit_expr(object, target)?;
                let name_key = self.string_constant(name, expr.span)?;
                self.builder.emit(
                    Instruction::make_abc(
                        OP_SELF,
                        target,
                        target,
                        u8::try_from(name_key).unwrap_or(0),
                    ),
                    line,
                );
                self.reserve(target.saturating_add(1).saturating_add(args.len() as u8));
                for (index, arg) in args.iter().enumerate() {
                    self.emit_expr(
                        &arg.expr,
                        target.saturating_add(2).saturating_add(index as u8),
                    )?;
                }
                let count = u8::try_from(args.len().saturating_add(2)).unwrap_or(251);
                self.builder
                    .emit(Instruction::make_abc(OP_CALL, target, count, 1), line);
            }
            ExprKind::Function(literal) => {
                let child = emit_function_proto(
                    &literal.params,
                    &literal.body,
                    None,
                    self.interface,
                    self.compiled,
                    self.current_outer_slots(),
                    self.context,
                )?;
                let index = self.builder.add_child_proto(child, expr.span)?;
                self.builder
                    .emit(Instruction::make_abx(OP_CLOSURE, target, index), line);
            }
            ExprKind::Match(match_expr) => {
                self.emit_match(match_expr, target)?;
            }
            ExprKind::Yield(value) => {
                if let Some(value) = value {
                    self.emit_expr(value, target)?;
                    self.builder
                        .emit(Instruction::make_abc(OP_YIELD, target, 1, 0), line);
                } else {
                    self.builder
                        .emit(Instruction::make_abc(OP_LOADNIL, target, 1, 0), line);
                    self.builder
                        .emit(Instruction::make_abc(OP_YIELD, target, 0, 0), line);
                }
            }
            _ => {
                self.builder
                    .emit(Instruction::make_abc(OP_LOADNIL, target, 1, 0), line);
            }
        }
        Ok(())
    }

    fn current_outer_slots(&self) -> BTreeMap<String, Slot> {
        let mut slots = self.outer.clone();
        for scope in &self.scopes {
            for (name, slot) in &scope.slots {
                slots.insert(name.clone(), slot.clone());
            }
        }
        slots
    }

    fn emit_type_methods(
        &mut self,
        table_reg: u8,
        type_name: &str,
        span: Span,
    ) -> Result<(), CompileError> {
        let methods: Vec<crate::ast::FnDecl> = self
            .compiled
            .module_ast
            .as_ref()
            .map(|module| {
                module
                    .statements
                    .iter()
                    .filter_map(|statement| match &statement.kind {
                        StmtKind::Fn(decl) if decl.method_type.as_deref() == Some(type_name) => {
                            Some(decl.as_ref().clone())
                        }
                        StmtKind::Export(export) => match &export.item {
                            crate::ast::ExportItem::Fn(decl)
                                if decl.method_type.as_deref() == Some(type_name) =>
                            {
                                Some(decl.as_ref().clone())
                            }
                            _ => None,
                        },
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        for decl in methods {
            let child = emit_function_proto(
                &decl.params,
                &decl.body,
                Some(type_name),
                self.interface,
                self.compiled,
                self.current_outer_slots(),
                self.context,
            )?;
            let index = self.builder.add_child_proto(child, span)?;
            let method_reg = self.fresh_reg(span)?;
            self.builder.emit(
                Instruction::make_abx(OP_CLOSURE, method_reg, index),
                span.line,
            );
            let key = self.string_constant(&decl.name, span)?;
            self.builder.emit(
                Instruction::make_abc(
                    OP_SETFIELD,
                    table_reg,
                    u8::try_from(key).unwrap_or(0),
                    method_reg,
                ),
                span.line,
            );
        }
        Ok(())
    }

    fn emit_pcall(
        &mut self,
        target: u8,
        args: &[crate::ast::Arg],
        span: Span,
    ) -> Result<(), CompileError> {
        let Some((callee, rest)) = args.split_first() else {
            self.builder
                .emit(Instruction::make_abc(OP_LOADNIL, target, 1, 0), span.line);
            return Ok(());
        };
        self.emit_expr(&callee.expr, target)?;
        self.reserve(target.saturating_add(rest.len() as u8));
        for (index, arg) in rest.iter().enumerate() {
            self.emit_expr(
                &arg.expr,
                target.saturating_add(1).saturating_add(index as u8),
            )?;
        }
        let count = u8::try_from(args.len()).unwrap_or(251);
        self.builder
            .emit(Instruction::make_abc(OP_PCALL, target, count, 0), span.line);
        Ok(())
    }

    fn emit_match(&mut self, match_expr: &MatchExpr, target: u8) -> Result<(), CompileError> {
        let line = match_expr.span.line;
        let subject = self.fresh_reg(match_expr.subject.span)?;
        self.emit_expr(&match_expr.subject, subject)?;
        let mut end_jumps = Vec::new();
        let arm_count = match_expr.arms.len();
        let mut last_failures = Vec::new();
        for (arm_index, arm) in match_expr.arms.iter().enumerate() {
            self.push_scope();
            let mut failures = Vec::new();
            self.emit_pattern(&arm.pattern, subject, &mut failures)?;
            if let Some(guard) = &arm.guard {
                let guard_reg = self.fresh_reg(guard.span)?;
                self.emit_expr(guard, guard_reg)?;
                self.builder
                    .emit(Instruction::make_abc(OP_TEST, guard_reg, 0, 0), line);
                let jump = self.builder.emit(Instruction::make_sj(OP_JMP, 0), line);
                failures.push(jump);
            }
            match &arm.body {
                MatchArmBody::Expr(expr) => self.emit_expr(expr, target)?,
                MatchArmBody::Block(block) => self.emit_block_value(block, target)?,
            }
            let end_jump = self.builder.emit(Instruction::make_sj(OP_JMP, 0), line);
            end_jumps.push(end_jump);
            self.scopes.pop();
            if arm_index + 1 == arm_count {
                last_failures = failures;
            } else {
                let next_arm = self.builder.code.len() as u32;
                for failure in failures {
                    patch_jump(self.builder, failure, next_arm);
                }
            }
        }
        let no_match = self.builder.code.len() as u32;
        for failure in last_failures {
            patch_jump(self.builder, failure, no_match);
        }
        self.builder
            .emit(Instruction::make_abc(OP_LOADNIL, target, 1, 0), line);
        let end = self.builder.code.len() as u32;
        for jump in end_jumps {
            patch_jump(self.builder, jump, end);
        }
        Ok(())
    }

    fn emit_pattern(
        &mut self,
        pattern: &Pattern,
        subject: u8,
        failures: &mut Vec<u32>,
    ) -> Result<(), CompileError> {
        let line = pattern.span.line;
        match &pattern.kind {
            PatternKind::Wildcard => {}
            PatternKind::Ident { name, .. } => {
                let register = self.fresh_reg(pattern.span)?;
                self.bind_slot(name.clone(), Slot::Reg(register));
                self.builder
                    .emit(Instruction::make_abc(OP_MOVE, register, subject, 0), line);
            }
            PatternKind::Literal(literal) => {
                let temp = self.fresh_reg(pattern.span)?;
                emit_const_value(
                    self.builder,
                    self.context,
                    &literal_value(literal),
                    temp,
                    line,
                )?;
                self.builder
                    .emit(Instruction::make_abc(OP_EQ, 0, subject, temp), line);
                let jump = self.builder.emit(Instruction::make_sj(OP_JMP, 0), line);
                failures.push(jump);
            }
            PatternKind::Tuple(elements) => {
                for (index, element) in elements.iter().enumerate() {
                    let temp = self.fresh_reg(element.span)?;
                    self.builder.emit(
                        Instruction::make_abc(OP_GETI, temp, subject, index as u8),
                        line,
                    );
                    self.emit_pattern(element, temp, failures)?;
                }
            }
            PatternKind::Array { elements, rest } => {
                let len_reg = self.fresh_reg(pattern.span)?;
                self.builder
                    .emit(Instruction::make_abc(OP_LEN, len_reg, subject, 0), line);
                self.builder.emit(
                    Instruction::make_abc(OP_LTI, 1, len_reg, elements.len() as u8),
                    line,
                );
                let jump = self.builder.emit(Instruction::make_sj(OP_JMP, 0), line);
                failures.push(jump);
                for (index, element) in elements.iter().enumerate() {
                    let temp = self.fresh_reg(element.span)?;
                    self.builder.emit(
                        Instruction::make_abc(OP_GETI, temp, subject, index as u8),
                        line,
                    );
                    self.emit_pattern(element, temp, failures)?;
                }
                if let Some(Some(name)) = rest {
                    let register = self.fresh_reg(pattern.span)?;
                    self.bind_slot(name.clone(), Slot::Reg(register));
                    self.builder
                        .emit(Instruction::make_abc(OP_MOVE, register, subject, 0), line);
                }
            }
            PatternKind::Struct { fields, .. } => {
                for field in fields {
                    let temp = self.fresh_reg(field.span)?;
                    let key = self.string_constant(&field.name, field.span)?;
                    self.builder.emit(
                        Instruction::make_abc(
                            OP_GETFIELD,
                            temp,
                            subject,
                            u8::try_from(key).unwrap_or(0),
                        ),
                        line,
                    );
                    self.emit_pattern(&field.pattern, temp, failures)?;
                }
            }
            PatternKind::Enum {
                type_name,
                variant,
                payload,
            } => {
                let tag_reg = self.fresh_reg(pattern.span)?;
                self.builder
                    .emit(Instruction::make_abc(OP_GETTAG, tag_reg, subject, 0), line);
                let variant_index = self.enum_variant_index(type_name, variant).unwrap_or(0);
                self.builder.emit(
                    Instruction::make_abc(OP_EQI, 0, tag_reg, variant_index),
                    line,
                );
                let failure = self.builder.emit(Instruction::make_sj(OP_JMP, 0), line);
                failures.push(failure);
                match payload {
                    crate::ast::EnumPatternPayload::Unit => {}
                    crate::ast::EnumPatternPayload::Tuple(elements) => {
                        let field_names = self.enum_variant_fields(type_name, variant);
                        for (index, element) in elements.iter().enumerate() {
                            let temp = self.fresh_reg(element.span)?;
                            if let Some(field_name) = field_names.get(index) {
                                let key = self.string_constant(field_name, element.span)?;
                                self.builder.emit(
                                    Instruction::make_abc(
                                        OP_GETFIELD,
                                        temp,
                                        subject,
                                        u8::try_from(key).unwrap_or(0),
                                    ),
                                    line,
                                );
                            } else {
                                self.builder.emit(
                                    Instruction::make_abc(OP_GETI, temp, subject, index as u8),
                                    line,
                                );
                            }
                            self.emit_pattern(element, temp, failures)?;
                        }
                    }
                    crate::ast::EnumPatternPayload::Struct { fields, .. } => {
                        for field in fields {
                            let temp = self.fresh_reg(field.span)?;
                            let key = self.string_constant(&field.name, field.span)?;
                            self.builder.emit(
                                Instruction::make_abc(
                                    OP_GETFIELD,
                                    temp,
                                    subject,
                                    u8::try_from(key).unwrap_or(0),
                                ),
                                line,
                            );
                            self.emit_pattern(&field.pattern, temp, failures)?;
                        }
                    }
                }
            }
            PatternKind::Or(alternatives) => {
                if let Some(first) = alternatives.first() {
                    self.emit_pattern(first, subject, failures)?;
                }
            }
        }
        Ok(())
    }

    fn emit_binary(
        &mut self,
        op: BinaryOp,
        left: &Expr,
        right: &Expr,
        target: u8,
        line: u32,
    ) -> Result<(), CompileError> {
        match op {
            BinaryOp::Eq
            | BinaryOp::Ne
            | BinaryOp::Lt
            | BinaryOp::Le
            | BinaryOp::Gt
            | BinaryOp::Ge => {
                let (opcode, expected, swap) = match op {
                    BinaryOp::Eq => (OP_EQ, 1, false),
                    BinaryOp::Ne => (OP_EQ, 0, false),
                    BinaryOp::Lt => (OP_LT, 1, false),
                    BinaryOp::Le => (OP_LE, 1, false),
                    BinaryOp::Gt => (OP_LT, 1, true),
                    BinaryOp::Ge => (OP_LE, 1, true),
                    _ => unreachable!(),
                };
                let right_reg = self.fresh_reg(span_of(right))?;
                if swap {
                    self.emit_expr(right, target)?;
                    self.emit_expr(left, right_reg)?;
                } else {
                    self.emit_expr(left, target)?;
                    self.emit_expr(right, right_reg)?;
                }
                self.builder.emit(
                    Instruction::make_abc(opcode, expected, target, right_reg),
                    line,
                );
                let true_jump = self.builder.emit(Instruction::make_sj(OP_JMP, 0), line);
                self.builder
                    .emit(Instruction::make_abc(OP_LOADBOOL, target, 0, 0), line);
                let end_jump = self.builder.emit(Instruction::make_sj(OP_JMP, 0), line);
                let true_label = self.builder.code.len() as u32;
                patch_jump(self.builder, true_jump, true_label);
                self.builder
                    .emit(Instruction::make_abc(OP_LOADBOOL, target, 1, 0), line);
                let end = self.builder.code.len() as u32;
                patch_jump(self.builder, end_jump, end);
            }
            BinaryOp::And => {
                self.emit_expr(left, target)?;
                self.builder
                    .emit(Instruction::make_abc(OP_TEST, target, 0, 0), line);
                let end_jump = self.builder.emit(Instruction::make_sj(OP_JMP, 0), line);
                self.emit_expr(right, target)?;
                let end = self.builder.code.len() as u32;
                patch_jump(self.builder, end_jump, end);
            }
            BinaryOp::Or => {
                self.emit_expr(left, target)?;
                self.builder
                    .emit(Instruction::make_abc(OP_TEST, target, 0, 1), line);
                let end_jump = self.builder.emit(Instruction::make_sj(OP_JMP, 0), line);
                self.emit_expr(right, target)?;
                let end = self.builder.code.len() as u32;
                patch_jump(self.builder, end_jump, end);
            }
            BinaryOp::NullCoalesce => {
                self.emit_expr(left, target)?;
                self.builder
                    .emit(Instruction::make_abc(OP_COALESCE, target, target, 0), line);
                let end_jump = self.builder.emit(Instruction::make_sj(OP_JMP, 0), line);
                self.emit_expr(right, target)?;
                let end = self.builder.code.len() as u32;
                patch_jump(self.builder, end_jump, end);
            }
            BinaryOp::In => {
                let right_reg = self.fresh_reg(span_of(right))?;
                self.emit_expr(left, target)?;
                self.emit_expr(right, right_reg)?;
                self.builder.emit(
                    Instruction::make_abc(OP_IN, target, target, right_reg),
                    line,
                );
            }
            _ => {
                let right_reg = self.fresh_reg(span_of(right))?;
                self.emit_expr(left, target)?;
                self.emit_expr(right, right_reg)?;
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
                self.builder.emit(
                    Instruction::make_abc(opcode, target, target, right_reg),
                    line,
                );
            }
        }
        Ok(())
    }

    fn emit_statement(&mut self, statement: &Stmt) -> Result<(), CompileError> {
        match &statement.kind {
            StmtKind::Type(_) => {}
            StmtKind::Fn(decl) => {
                if self.is_module_level() && decl.method_type.is_none() {
                    let _ = decl;
                }
            }
            StmtKind::Var(var) => {
                self.emit_var_decl(var)?;
            }
            StmtKind::Import(_) => {}
            StmtKind::Export(export) => {
                if let crate::ast::ExportItem::Var(var) = &export.item {
                    self.emit_var_decl(var)?;
                }
            }
            StmtKind::Defer(defer) => match &defer.body {
                DeferBody::Block(block) => {
                    if let Some(scope) = self.scopes.last_mut() {
                        scope.defers.push(DeferAction::Block(block.clone()));
                    }
                }
                DeferBody::Var(var) => {
                    let register = self.fresh_reg(var.span)?;
                    if let Some(init) = &var.init {
                        self.emit_expr(init, register)?;
                    } else {
                        self.builder.emit(
                            Instruction::make_abc(OP_LOADNIL, register, 1, 0),
                            var.span.line,
                        );
                    }
                    if let PatternKind::Ident { name, .. } = &var.pattern.kind {
                        self.bind_slot(name.clone(), Slot::Reg(register));
                    }
                    if let Some(scope) = self.scopes.last_mut() {
                        scope.defers.push(DeferAction::Close {
                            register,
                            span: defer.span,
                        });
                    }
                }
            },
            StmtKind::Return(value) => {
                if !self.is_function {
                    return Err(self.error("return outside function", statement.span));
                }
                let line = statement.span.line;
                if let Some(value) = value {
                    let tail_callable = matches!(
                        &value.kind,
                        ExprKind::Call { callee, .. }
                            if !matches!(&callee.kind, ExprKind::Ident(name) if name == "pcall")
                    );
                    if tail_callable {
                        let ExprKind::Call { callee, args } = &value.kind else {
                            unreachable!();
                        };
                        let base = self.fresh_reg(value.span)?;
                        self.emit_expr(callee, base)?;
                        self.reserve(base.saturating_add(args.len() as u8));
                        for (index, arg) in args.iter().enumerate() {
                            self.emit_expr(
                                &arg.expr,
                                base.saturating_add(1).saturating_add(index as u8),
                            )?;
                        }
                        let count = u8::try_from(args.len().saturating_add(1)).unwrap_or(251);
                        self.builder
                            .emit(Instruction::make_abc(OP_TAILCALL, base, count, 0), line);
                    } else {
                        let reg = self.fresh_reg(span_of(value))?;
                        self.emit_expr(value, reg)?;
                        self.builder
                            .emit(Instruction::make_abc(OP_RETURN, reg, 1, 0), line);
                    }
                } else {
                    self.builder
                        .emit(Instruction::make_abc(OP_RETURN, 0, 0, 0), line);
                }
            }
            StmtKind::Break => {
                let line = statement.span.line;
                let Some(loop_ctx) = self.loop_stack.last_mut() else {
                    return Err(self.error("break outside loop", statement.span));
                };
                if let Some(target) = loop_ctx.break_target {
                    let pc = self.builder.code.len() as u32;
                    self.builder.emit(Instruction::make_sj(OP_JMP, 0), line);
                    let offset = target as i32 - (pc as i32 + 1);
                    self.builder.code[pc as usize] = Instruction::make_sj(OP_JMP, offset);
                } else {
                    let patch = self.builder.emit(Instruction::make_sj(OP_JMP, 0), line);
                    loop_ctx.break_patches.push(patch);
                }
            }
            StmtKind::Continue => {
                let line = statement.span.line;
                let continue_target = {
                    let Some(loop_ctx) = self.loop_stack.last() else {
                        return Err(self.error("continue outside loop", statement.span));
                    };
                    loop_ctx.continue_target
                };
                if let Some(target) = continue_target {
                    let pc = self.builder.code.len() as u32;
                    self.builder.emit(
                        Instruction::make_sj(OP_JMP, target as i32 - (pc as i32 + 1)),
                        line,
                    );
                } else {
                    let patch = self.builder.emit(Instruction::make_sj(OP_JMP, 0), line);
                    self.loop_stack
                        .last_mut()
                        .expect("loop context")
                        .continue_patches
                        .push(patch);
                }
            }
            StmtKind::If(if_expr) => {
                let temp = self.fresh_reg(if_expr.span)?;
                self.emit_if(if_expr, temp)?;
            }
            StmtKind::While(while_stmt) => self.emit_while(while_stmt)?,
            StmtKind::Loop(loop_stmt) => self.emit_loop(&loop_stmt.body, loop_stmt.span)?,
            StmtKind::For(for_stmt) => self.emit_for(for_stmt)?,
            StmtKind::Match(match_expr) => {
                let temp = self.fresh_reg(match_expr.span)?;
                self.emit_match(match_expr, temp)?;
            }
            StmtKind::Block(block) => self.emit_block(block)?,
            StmtKind::Assign { op, target, value } => {
                self.emit_assignment(*op, target, value, statement.span)?;
            }
            StmtKind::Expr(expr_stmt) => {
                let temp = self.fresh_reg(expr_stmt.expr.span)?;
                self.emit_expr(&expr_stmt.expr, temp)?;
            }
        }
        Ok(())
    }

    fn is_module_level(&self) -> bool {
        !self.is_function
    }

    fn emit_var_decl(&mut self, var: &crate::ast::VarDecl) -> Result<(), CompileError> {
        let PatternKind::Ident { name, .. } = &var.pattern.kind else {
            if let Some(init) = &var.init {
                let temp = self.fresh_reg(init.span)?;
                self.emit_expr(init, temp)?;
                self.bind_decl_pattern(&var.pattern, temp)?;
            }
            return Ok(());
        };
        if matches!(var.kind, crate::ast::BindingKind::Const) {
            if let Some(init) = &var.init
                && let Some(value) = fold_constant_expr(init)
            {
                self.bind_slot(name.clone(), Slot::Const(value));
            }
            return Ok(());
        }
        let register = match self.lookup_slot(name) {
            Some(Slot::Reg(register)) => register,
            _ => {
                let register = self.fresh_reg(var.span)?;
                self.bind_slot(name.clone(), Slot::Reg(register));
                register
            }
        };
        if let Some(init) = &var.init {
            self.emit_expr(init, register)?;
        } else {
            self.builder.emit(
                Instruction::make_abc(OP_LOADNIL, register, 1, 0),
                var.span.line,
            );
        }
        Ok(())
    }

    fn bind_decl_pattern(&mut self, pattern: &Pattern, source: u8) -> Result<(), CompileError> {
        match &pattern.kind {
            PatternKind::Ident { name, .. } => {
                if let Some(Slot::Reg(register)) = self.lookup_slot(name) {
                    if register != source {
                        self.builder.emit(
                            Instruction::make_abc(OP_MOVE, register, source, 0),
                            pattern.span.line,
                        );
                    }
                } else {
                    let register = self.fresh_reg(pattern.span)?;
                    self.bind_slot(name.clone(), Slot::Reg(register));
                    self.builder.emit(
                        Instruction::make_abc(OP_MOVE, register, source, 0),
                        pattern.span.line,
                    );
                }
            }
            PatternKind::Tuple(elements) => {
                for (index, element) in elements.iter().enumerate() {
                    let temp = self.fresh_reg(element.span)?;
                    self.builder.emit(
                        Instruction::make_abc(OP_GETI, temp, source, index as u8),
                        pattern.span.line,
                    );
                    self.bind_decl_pattern(element, temp)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn emit_while(&mut self, while_stmt: &WhileStmt) -> Result<(), CompileError> {
        let line = while_stmt.span.line;
        let start = self.builder.code.len() as u32;
        let condition = self.fresh_reg(while_stmt.span)?;
        self.emit_expr(&while_stmt.condition, condition)?;
        self.builder
            .emit(Instruction::make_abc(OP_TEST, condition, 0, 0), line);
        let exit_jump = self.builder.emit(Instruction::make_sj(OP_JMP, 0), line);
        self.loop_stack.push(LoopContext {
            continue_target: Some(start),
            continue_patches: Vec::new(),
            break_patches: Vec::new(),
            break_target: None,
        });
        self.emit_block(&while_stmt.body)?;
        let back = self.builder.code.len() as u32;
        self.builder.emit(
            Instruction::make_sj(OP_JMP, start as i32 - (back as i32 + 1)),
            line,
        );
        let end = self.builder.code.len() as u32;
        patch_jump(self.builder, exit_jump, end);
        let ctx = self.loop_stack.pop().expect("loop context");
        for patch in ctx.break_patches {
            patch_jump(self.builder, patch, end);
        }
        Ok(())
    }

    fn emit_loop(&mut self, body: &Block, span: Span) -> Result<(), CompileError> {
        let line = span.line;
        let start = self.builder.code.len() as u32;
        self.loop_stack.push(LoopContext {
            continue_target: Some(start),
            continue_patches: Vec::new(),
            break_patches: Vec::new(),
            break_target: None,
        });
        self.emit_block(body)?;
        let back = self.builder.code.len() as u32;
        self.builder.emit(
            Instruction::make_sj(OP_JMP, start as i32 - (back as i32 + 1)),
            line,
        );
        let end = self.builder.code.len() as u32;
        let ctx = self.loop_stack.pop().expect("loop context");
        for patch in ctx.break_patches {
            patch_jump(self.builder, patch, end);
        }
        Ok(())
    }

    fn emit_for(&mut self, for_stmt: &crate::ast::ForStmt) -> Result<(), CompileError> {
        if let ExprKind::Range {
            start,
            end,
            inclusive,
            step,
        } = &for_stmt.iterable.kind
        {
            self.emit_range_for(for_stmt, start, end, *inclusive, step.as_deref())
        } else {
            self.emit_iterable_for(for_stmt)
        }
    }

    fn emit_iterable_for(&mut self, for_stmt: &crate::ast::ForStmt) -> Result<(), CompileError> {
        let line = for_stmt.span.line;
        let base = self.next_reg;
        self.reserve(base.saturating_add(3));
        self.builder
            .emit(Instruction::make_abc(OP_LOADI, base, 0, 0), line);
        self.emit_expr(&for_stmt.iterable, base.saturating_add(1))?;
        let start = self.builder.code.len() as u32;
        let forin_pc = self
            .builder
            .emit(Instruction::make_asbx(OP_FORIN, base, 0), line);
        self.push_scope();
        let ForBindings { patterns, .. } = &for_stmt.bindings;
        if patterns.len() >= 2 {
            self.bind_pattern(&patterns[0], base.saturating_add(2));
            self.bind_pattern(&patterns[1], base.saturating_add(3));
        } else if let Some(pattern) = patterns.first() {
            self.bind_pattern(pattern, base.saturating_add(3));
        }
        self.loop_stack.push(LoopContext {
            continue_target: Some(start),
            continue_patches: Vec::new(),
            break_patches: Vec::new(),
            break_target: None,
        });
        for statement in &for_stmt.body.statements {
            self.emit_statement(statement)?;
        }
        let ctx = self.loop_stack.pop().expect("loop context");
        self.pop_scope()?;
        self.builder.emit(
            Instruction::make_abc(OP_CLOSE, base.saturating_add(2), 0, 0),
            line,
        );
        let back = self.builder.code.len() as u32;
        self.builder.emit(
            Instruction::make_sj(OP_JMP, start as i32 - (back as i32 + 1)),
            line,
        );
        let end = self.builder.code.len() as u32;
        let offset = end as i32 - (forin_pc as i32 + 1);
        self.builder.code[forin_pc as usize] = Instruction::make_asbx(OP_FORIN, base, offset);
        for patch in ctx.break_patches {
            patch_jump(self.builder, patch, end);
        }
        Ok(())
    }

    fn emit_range_for(
        &mut self,
        for_stmt: &crate::ast::ForStmt,
        start: &Expr,
        end: &Expr,
        inclusive: bool,
        step: Option<&Expr>,
    ) -> Result<(), CompileError> {
        let line = for_stmt.span.line;
        let base = self.next_reg;
        self.reserve(base.saturating_add(3));
        self.emit_expr(start, base)?;
        self.emit_expr(end, base.saturating_add(1))?;
        if let Some(step) = step {
            self.emit_expr(step, base.saturating_add(2))?;
        } else {
            self.builder.emit(
                Instruction::make_abc(OP_LOADNIL, base.saturating_add(2), 1, 0),
                line,
            );
        }
        self.builder.emit(
            Instruction::make_abc(OP_LOADBOOL, base.saturating_add(3), u8::from(inclusive), 0),
            line,
        );
        let prep_pc = self
            .builder
            .emit(Instruction::make_asbx(OP_FORPREP, base, 0), line);
        let body_start = self.builder.code.len() as u32;
        self.push_scope();
        if let Some(pattern) = for_stmt.bindings.patterns.first() {
            self.bind_pattern(pattern, base);
        }
        self.loop_stack.push(LoopContext {
            continue_target: None,
            continue_patches: Vec::new(),
            break_patches: Vec::new(),
            break_target: None,
        });
        for statement in &for_stmt.body.statements {
            self.emit_statement(statement)?;
        }
        let ctx = self.loop_stack.pop().expect("loop context");
        self.pop_scope()?;
        let forloop_pc = self
            .builder
            .emit(Instruction::make_asbx(OP_FORLOOP, base, 0), line);
        for patch in ctx.continue_patches {
            patch_jump(self.builder, patch, forloop_pc);
        }
        let end_pc = self.builder.code.len() as u32;
        patch_asbx(self.builder, prep_pc, end_pc);
        patch_asbx(self.builder, forloop_pc, body_start);
        for patch in ctx.break_patches {
            patch_jump(self.builder, patch, end_pc);
        }
        Ok(())
    }

    fn bind_pattern(&mut self, pattern: &Pattern, register: u8) {
        if let PatternKind::Ident { name, .. } = &pattern.kind {
            self.bind_slot(name.clone(), Slot::Reg(register));
        }
    }

    fn emit_assignment(
        &mut self,
        op: AssignOp,
        target: &Expr,
        value: &Expr,
        span: Span,
    ) -> Result<(), CompileError> {
        let line = span.line;
        match &target.kind {
            ExprKind::Ident(name) => {
                let register = match self.lookup_slot(name) {
                    Some(Slot::Reg(register)) => register,
                    Some(Slot::Const(_)) => {
                        return Err(self.error(format!("Cannot assign to const '{name}'"), span));
                    }
                    None => {
                        let register = self.fresh_reg(span)?;
                        self.bind_slot(name.clone(), Slot::Reg(register));
                        register
                    }
                };
                if op == AssignOp::Assign {
                    self.emit_expr(value, register)?;
                } else {
                    let current = self.fresh_reg(span)?;
                    self.builder
                        .emit(Instruction::make_abc(OP_MOVE, current, register, 0), line);
                    let rhs = self.fresh_reg(span_of(value))?;
                    self.emit_expr(value, rhs)?;
                    let binary = compound_binary(op);
                    let opcode = binary_opcode(binary);
                    self.builder
                        .emit(Instruction::make_abc(opcode, register, current, rhs), line);
                }
            }
            ExprKind::Field { object, name } => {
                let object_reg = self.fresh_reg(span_of(object))?;
                self.emit_expr(object, object_reg)?;
                let key = self.string_constant(name, target.span)?;
                if op == AssignOp::Assign {
                    let value_reg = self.fresh_reg(span_of(value))?;
                    self.emit_expr(value, value_reg)?;
                    self.builder.emit(
                        Instruction::make_abc(
                            OP_SETFIELD,
                            object_reg,
                            u8::try_from(key).unwrap_or(0),
                            value_reg,
                        ),
                        line,
                    );
                } else {
                    let current = self.fresh_reg(span)?;
                    self.builder.emit(
                        Instruction::make_abc(
                            OP_GETFIELD,
                            current,
                            object_reg,
                            u8::try_from(key).unwrap_or(0),
                        ),
                        line,
                    );
                    let rhs = self.fresh_reg(span_of(value))?;
                    self.emit_expr(value, rhs)?;
                    let result = self.fresh_reg(span)?;
                    self.builder.emit(
                        Instruction::make_abc(
                            binary_opcode(compound_binary(op)),
                            result,
                            current,
                            rhs,
                        ),
                        line,
                    );
                    self.builder.emit(
                        Instruction::make_abc(
                            OP_SETFIELD,
                            object_reg,
                            u8::try_from(key).unwrap_or(0),
                            result,
                        ),
                        line,
                    );
                }
            }
            ExprKind::Index { object, index } => {
                let object_reg = self.fresh_reg(span_of(object))?;
                self.emit_expr(object, object_reg)?;
                let key_reg = self.fresh_reg(span_of(index))?;
                self.emit_expr(index, key_reg)?;
                if op == AssignOp::Assign {
                    let value_reg = self.fresh_reg(span_of(value))?;
                    self.emit_expr(value, value_reg)?;
                    self.builder.emit(
                        Instruction::make_abc(OP_SETTAB, object_reg, key_reg, value_reg),
                        line,
                    );
                } else {
                    let current = self.fresh_reg(span)?;
                    self.builder.emit(
                        Instruction::make_abc(OP_GETTAB, current, object_reg, key_reg),
                        line,
                    );
                    let rhs = self.fresh_reg(span_of(value))?;
                    self.emit_expr(value, rhs)?;
                    let result = self.fresh_reg(span)?;
                    self.builder.emit(
                        Instruction::make_abc(
                            binary_opcode(compound_binary(op)),
                            result,
                            current,
                            rhs,
                        ),
                        line,
                    );
                    self.builder.emit(
                        Instruction::make_abc(OP_SETTAB, object_reg, key_reg, result),
                        line,
                    );
                }
            }
            _ => {
                let temp = self.fresh_reg(span)?;
                self.emit_expr(target, temp)?;
            }
        }
        Ok(())
    }
}

fn literal_value(literal: &Literal) -> ConstValue {
    match literal {
        Literal::Nil => ConstValue::Nil,
        Literal::Bool(value) => ConstValue::Bool(*value),
        Literal::Int(value) => ConstValue::Int(*value),
        Literal::Float(value) => ConstValue::Float(*value),
        Literal::String(bytes) => ConstValue::String(String::from_utf8_lossy(bytes).into_owned()),
    }
}

fn span_of(expr: &Expr) -> Span {
    expr.span
}

fn compound_binary(op: AssignOp) -> BinaryOp {
    match op {
        AssignOp::AddAssign => BinaryOp::Add,
        AssignOp::SubAssign => BinaryOp::Sub,
        AssignOp::MulAssign => BinaryOp::Mul,
        AssignOp::DivAssign => BinaryOp::Div,
        AssignOp::ModAssign => BinaryOp::Mod,
        AssignOp::PowAssign => BinaryOp::Pow,
        AssignOp::BitAndAssign => BinaryOp::BitAnd,
        AssignOp::BitOrAssign => BinaryOp::BitOr,
        AssignOp::BitXorAssign => BinaryOp::BitXor,
        AssignOp::ShlAssign => BinaryOp::Shl,
        AssignOp::ShrAssign => BinaryOp::Shr,
        AssignOp::Assign => BinaryOp::Add,
    }
}

fn binary_opcode(op: BinaryOp) -> u8 {
    match op {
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
        _ => OP_ADD,
    }
}

fn patch_jump(builder: &mut ProtoBuilder, index: u32, target: u32) {
    let offset = target as i32 - (index as i32 + 1);
    let instruction = &mut builder.code[index as usize];
    *instruction = Instruction::make_sj(instruction.opcode_raw(), offset);
}

fn patch_asbx(builder: &mut ProtoBuilder, index: u32, target: u32) {
    let offset = target as i32 - (index as i32 + 1);
    let instruction = builder.code[index as usize];
    builder.code[index as usize] =
        Instruction::make_asbx(instruction.opcode_raw(), instruction.a(), offset);
}

fn intern_name(
    context: &mut ProtoContext<'_>,
    name: &str,
    span: Span,
) -> Result<*mut ObjString, CompileError> {
    let alloc = &mut *context.alloc;
    let all_objects = &mut *context.all_objects;
    context
        .pool
        .intern_always(alloc, all_objects, context.gc_color, name.as_bytes())
        .map(|string| string.as_ptr())
        .ok_or_else(|| CompileError::at(ElaraStatus::ErrOom, "Out of memory", span))
}

fn ensure_type_descriptor(
    context: &mut ProtoContext<'_>,
    interface: &ModuleInterface,
    name: &str,
    span: Span,
) -> Result<Value, CompileError> {
    if let Some(value) = context.type_descriptors.get(name).copied() {
        return Ok(value);
    }
    let Some(declaration) = interface.types.get(name) else {
        return Err(CompileError::syntax(format!("Unknown type '{name}'"), span));
    };
    let value = match &declaration.kind {
        TypeDeclKind::Struct(struct_decl) => {
            let type_name = intern_name(context, &struct_decl.name, span)?;
            let mut fields = Vec::with_capacity(struct_decl.fields.len());
            for field in &struct_decl.fields {
                fields.push(FieldDesc::new(
                    intern_name(context, &field.name, span)?,
                    null_mut(),
                ));
            }
            let Some(descriptor) = ObjStructType::new(
                context.alloc,
                context.all_objects,
                context.gc_color,
                type_name,
                &fields,
            ) else {
                return Err(CompileError::at(ElaraStatus::ErrOom, "Out of memory", span));
            };
            Value::from_obj(descriptor.cast::<GcHeader>(), ObjType::StructType)
        }
        TypeDeclKind::Enum(enum_decl) => {
            let type_name = intern_name(context, &enum_decl.name, span)?;
            let mut variants = Vec::with_capacity(enum_decl.variants.len());
            for variant in &enum_decl.variants {
                let variant_name = intern_name(context, &variant.name, span)?;
                let field_count = variant.fields.len();
                let fields_ptr = if field_count == 0 {
                    null_mut()
                } else {
                    let mut fields = Vec::with_capacity(field_count);
                    for field in &variant.fields {
                        fields.push(FieldDesc::new(
                            intern_name(context, &field.name, span)?,
                            null_mut(),
                        ));
                    }
                    let bytes = field_count
                        .checked_mul(core::mem::size_of::<FieldDesc>())
                        .ok_or_else(|| {
                            CompileError::at(ElaraStatus::ErrOom, "Out of memory", span)
                        })?;
                    let Some(raw) = context.alloc.alloc_bytes(bytes) else {
                        return Err(CompileError::at(ElaraStatus::ErrOom, "Out of memory", span));
                    };
                    let ptr = raw.as_ptr().cast::<FieldDesc>();
                    // SAFETY: `ptr` owns `field_count` FieldDesc slots.
                    unsafe {
                        core::ptr::copy_nonoverlapping(fields.as_ptr(), ptr, field_count);
                    }
                    ptr
                };
                variants.push(VariantDesc::new(
                    variant_name,
                    fields_ptr,
                    u16::try_from(field_count).unwrap_or(u16::MAX),
                ));
            }
            let Some(descriptor) = ObjEnumType::new(
                context.alloc,
                context.all_objects,
                context.gc_color,
                type_name,
                &variants,
            ) else {
                return Err(CompileError::at(ElaraStatus::ErrOom, "Out of memory", span));
            };
            Value::from_obj(descriptor.cast::<GcHeader>(), ObjType::EnumType)
        }
        TypeDeclKind::Alias(_) => {
            return Err(CompileError::syntax(
                format!("Type '{name}' is not a struct or enum"),
                span,
            ));
        }
    };
    context.type_descriptors.insert(name.to_string(), value);
    Ok(value)
}

fn emit_function_proto(
    params: &crate::ast::FnParams,
    body: &FnBody,
    method_type: Option<&str>,
    interface: &ModuleInterface,
    compiled: &CompiledModule,
    outer: BTreeMap<String, Slot>,
    context: &mut ProtoContext<'_>,
) -> Result<*mut ObjProto, CompileError> {
    let name = "<function>";
    let mut builder = ProtoBuilder::new(name);
    if method_type.is_some() {
        builder.flags = PROTO_FLAG_METHOD;
    }
    let method_offset = u8::from(method_type.is_some());
    builder.num_params = params.params.len() as u8 + method_offset;
    builder.is_vararg = params.variadic.is_some();
    builder.max_stack_size = 255;
    let start = builder.num_params.max(1);
    let mut emitter = Emitter::new(&mut builder, context, interface, compiled, start, true);
    emitter.outer = outer;
    if method_type.is_some() {
        emitter.bind_slot("self".to_string(), Slot::Reg(0));
    }
    for (index, param) in params.params.iter().enumerate() {
        emitter.bind_slot(param.name.clone(), Slot::Reg(index as u8 + method_offset));
    }
    let result = match body {
        FnBody::Block(block) => {
            let mut emitted_return = false;
            for statement in &block.statements {
                emitter.emit_statement(statement)?;
                if matches!(statement.kind, StmtKind::Return(_)) {
                    emitted_return = true;
                }
            }
            emitter.pop_scope()?;
            if !emitted_return {
                emitter
                    .builder
                    .emit(Instruction::make_abc(OP_RETURN, 0, 0, 0), 1);
            }
            Ok(())
        }
        FnBody::Expr(expr) => {
            let reg = emitter.fresh_reg(expr.span)?;
            emitter.emit_expr(expr, reg)?;
            emitter.pop_scope()?;
            emitter
                .builder
                .emit(Instruction::make_abc(OP_RETURN, reg, 1, 0), expr.span.line);
            Ok(())
        }
    };
    result?;
    if !matches!(
        emitter
            .builder
            .code
            .last()
            .map(|instruction| instruction.opcode_raw()),
        Some(OP_RETURN | OP_JMP)
    ) {
        emitter
            .builder
            .emit(Instruction::make_abc(OP_RETURN, 0, 0, 0), 1);
    }
    drop(emitter);
    builder.max_stack_size = 255;
    builder.build(context)
}

pub fn emit_module_program(
    compiled: &CompiledModule,
    builder: &mut ProtoBuilder,
    context: &mut ProtoContext<'_>,
) -> Result<BTreeMap<String, u8>, CompileError> {
    let Some(module) = compiled.module_ast.as_ref() else {
        return Ok(BTreeMap::new());
    };
    let mut max_compiled_register = 1u8;
    for binding in &compiled.bindings {
        if let Some(register) = binding.register {
            max_compiled_register = max_compiled_register.max(register);
        }
    }
    for import in &compiled.imports {
        for binding in &import.bindings {
            if let Some(register) = binding.register {
                max_compiled_register = max_compiled_register.max(register);
            }
        }
    }
    let start = max_compiled_register.saturating_add(1).max(2);
    let mut emitter = Emitter::new(
        builder,
        context,
        &compiled.interface,
        compiled,
        start,
        false,
    );
    for import in &compiled.imports {
        for binding in &import.bindings {
            if binding.kind != crate::compiler::CompiledImportBindingKind::Type
                && let Some(register) = binding.register
            {
                emitter.bind_slot(binding.local_name.clone(), Slot::Reg(register));
                emitter.max_reg = emitter.max_reg.max(register + 1);
                emitter.next_reg = emitter.next_reg.max(register + 1);
            }
        }
    }
    for statement in &module.statements {
        let var = match &statement.kind {
            StmtKind::Var(var) => Some(var.as_ref()),
            StmtKind::Export(export) => match &export.item {
                crate::ast::ExportItem::Var(var) => Some(var.as_ref()),
                _ => None,
            },
            _ => None,
        };
        if let Some(var) = var
            && let PatternKind::Ident { name, .. } = &var.pattern.kind
        {
            if matches!(var.kind, crate::ast::BindingKind::Const) {
                if let Some(init) = &var.init
                    && let Some(value) = fold_constant_expr(init)
                {
                    emitter.bind_slot(name.clone(), Slot::Const(value));
                }
                continue;
            }
            let register = compiled
                .bindings
                .iter()
                .find(|binding| binding.name == *name)
                .and_then(|binding| binding.register)
                .unwrap_or(start);
            emitter.bind_slot(name.clone(), Slot::Reg(register));
            emitter.max_reg = emitter.max_reg.max(register + 1);
            emitter.next_reg = emitter.next_reg.max(register + 1);
        }
    }
    let mut hoisted_functions = Vec::new();
    let mut function_registers = BTreeMap::new();
    for statement in &module.statements {
        let decl = match &statement.kind {
            StmtKind::Fn(decl) => Some(decl.as_ref()),
            StmtKind::Export(export) => match &export.item {
                crate::ast::ExportItem::Fn(decl) => Some(decl.as_ref()),
                _ => None,
            },
            _ => None,
        };
        if let Some(decl) = decl
            && decl.method_type.is_none()
            && emitter.lookup_slot(&decl.name).is_none()
        {
            let register = emitter.fresh_reg(decl.span)?;
            emitter.bind_slot(decl.name.clone(), Slot::Reg(register));
            function_registers.insert(decl.name.clone(), register);
            hoisted_functions.push((decl.clone(), register));
        }
    }
    let outer_slots = emitter.current_outer_slots();
    for (decl, register) in hoisted_functions {
        let child = emit_function_proto(
            &decl.params,
            &decl.body,
            None,
            emitter.interface,
            emitter.compiled,
            outer_slots.clone(),
            emitter.context,
        )?;
        let index = emitter.builder.add_child_proto(child, decl.span)?;
        emitter.builder.emit(
            Instruction::make_abx(OP_CLOSURE, register, index),
            decl.span.line,
        );
    }
    emitter.register_declared_type_methods()?;
    for statement in &module.statements {
        let is_declaration = match &statement.kind {
            StmtKind::Var(_) => true,
            StmtKind::Export(export) => matches!(&export.item, crate::ast::ExportItem::Var(_)),
            _ => false,
        };
        let emit = match &statement.kind {
            StmtKind::Fn(_) | StmtKind::Import(_) | StmtKind::Type(_) => false,
            StmtKind::Export(export) => {
                matches!(&export.item, crate::ast::ExportItem::Var(_))
            }
            _ => true,
        };
        if emit {
            let saved = emitter.next_reg;
            emitter.emit_statement(statement)?;
            if !is_declaration {
                emitter.next_reg = saved;
            }
        }
    }
    emitter.register_module_type_constants()?;
    emitter.pop_scope()?;
    drop(emitter);
    Ok(function_registers)
}
