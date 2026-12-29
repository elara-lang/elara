use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{
    AssignOp, BindingKind, Block, EnumPatternPayload, Expr, ExprKind, FnDecl, MatchArmBody,
    MatchExpr, Pattern, PatternKind, Span, Stmt, StmtKind, TypeExpr, VarDecl,
};

use super::{
    AssignmentStep, CompileError, CompiledAssignment, CompiledBinding, CompiledBlockValue,
    CompiledPlace, CompiledPlaceKind, CompiledTypeCheck, Compiler, Symbol, SymbolKind,
    TypeCheckBoundary, validate_pattern,
};

impl Compiler {
    pub(super) fn analyze_block(&mut self, block: &Block) -> Result<(), CompileError> {
        let _ = self.analyze_block_value(block)?;
        Ok(())
    }

    pub(super) fn analyze_block_value(
        &mut self,
        block: &Block,
    ) -> Result<CompiledBlockValue, CompileError> {
        self.push_scope();
        let result: Result<CompiledBlockValue, CompileError> = (|| {
            for statement in &block.statements {
                self.analyze_statement(statement)?;
            }
            match block.value_expression() {
                Some(expr) => Ok(CompiledBlockValue::Expr(self.compile_expr_info(expr)?)),
                None => Ok(CompiledBlockValue::Nil),
            }
        })();
        if result.is_ok() {
            let loop_id = self.loop_stack.last().copied();
            self.record_scope_close(block.span, loop_id, loop_id.is_some());
        }
        self.pop_scope();
        result
    }

    pub(super) fn analyze_statement(&mut self, statement: &Stmt) -> Result<(), CompileError> {
        match &statement.kind {
            StmtKind::Type(_) => Ok(()),
            StmtKind::Fn(decl) => self.analyze_function_declaration(decl),
            StmtKind::Var(var) => self.analyze_var_decl(var),
            StmtKind::Import(_) => {
                if !self.at_module_top_level() {
                    return Err(CompileError::syntax(
                        "import is only allowed at module top level",
                        statement.span,
                    ));
                }
                Ok(())
            }
            StmtKind::Export(export) => {
                if !self.at_module_top_level() {
                    return Err(CompileError::syntax(
                        "export is only allowed at module top level",
                        export.span,
                    ));
                }
                self.analyze_export(export)
            }
            StmtKind::Defer(defer) => self.analyze_defer(defer),
            StmtKind::Return(value) => self.analyze_return(statement.span, value.as_deref()),
            StmtKind::Break => self.analyze_break(statement.span),
            StmtKind::Continue => self.analyze_continue(statement.span),
            StmtKind::If(if_expr) => self.analyze_if_expr(if_expr),
            StmtKind::While(while_stmt) => self.analyze_while(while_stmt),
            StmtKind::Loop(loop_stmt) => self.analyze_loop(loop_stmt),
            StmtKind::For(for_stmt) => {
                if matches!(&for_stmt.iterable.kind, ExprKind::Range { .. }) {
                    self.analyze_range_for(for_stmt)
                } else {
                    self.analyze_iterable_for(for_stmt)
                }
            }
            StmtKind::Match(match_expr) => self.analyze_match_expr(match_expr),
            StmtKind::Block(block) => self.analyze_block(block),
            StmtKind::Assign { op, target, value } => self.analyze_assignment(*op, target, value),
            StmtKind::Expr(expr_stmt) => self.analyze_expr(&expr_stmt.expr),
        }
    }

    pub(super) fn analyze_function_declaration(
        &mut self,
        decl: &FnDecl,
    ) -> Result<(), CompileError> {
        let at_module_top = self.at_module_top_level();
        if decl.method_type.is_some() {
            if !at_module_top {
                return Err(CompileError::syntax(
                    "Method declarations are only allowed at module top level",
                    decl.span,
                ));
            }
            return self.compile_declared_function(decl);
        }
        let hoisted_module = at_module_top && self.module_hoisted_functions.contains(&decl.name);
        if !hoisted_module {
            if self.current_scope_contains(&decl.name) {
                return Err(CompileError::syntax(
                    format!("Duplicate binding '{}' in this scope", decl.name),
                    decl.span,
                ));
            }
            self.insert_symbol_current(
                decl.name.clone(),
                Symbol {
                    kind: SymbolKind::Function,
                    register: None,
                    const_value: None,
                    annotation: None,
                },
            );
        }
        self.compile_declared_function(decl)
    }

    pub(super) fn compile_declared_function(&mut self, decl: &FnDecl) -> Result<(), CompileError> {
        self.compile_function(
            &decl.name,
            &decl.params,
            &decl.body,
            decl.method_type.as_deref(),
            decl.return_type.as_ref(),
        )
    }

    pub(super) fn analyze_var_decl(&mut self, var: &VarDecl) -> Result<(), CompileError> {
        validate_pattern(&var.pattern, &self.types)?;
        let mut names = Vec::new();
        collect_pattern_names(&var.pattern, &mut names);
        let mut seen = BTreeSet::new();
        for (name, span) in &names {
            if !seen.insert(name.clone()) || self.current_scope_contains(name) {
                return Err(CompileError::syntax(
                    format!("Duplicate binding '{name}' in this scope"),
                    *span,
                ));
            }
        }

        self.pending
            .push(names.iter().map(|(name, _)| name.clone()).collect());
        let eval_result = match var.kind {
            BindingKind::Const => match &var.init {
                Some(init) => self.eval_const_expr(init).map(Some),
                None => Err(CompileError::syntax(
                    "const initializer must be a compile-time constant",
                    var.span,
                )),
            },
            BindingKind::Let | BindingKind::Var => match &var.init {
                Some(init) => self.analyze_expr(init).map(|()| None),
                None => Ok(None),
            },
        };
        self.pending.pop();
        let const_value = eval_result?;
        let mutable = var.kind == BindingKind::Var;
        let scope_depth = self.current_scope_depth();
        let simple_ident = matches!(var.pattern.kind, PatternKind::Ident { .. });
        let mut pattern_annotations = BTreeMap::new();
        collect_pattern_annotations(&var.pattern, &mut pattern_annotations);
        for (name, span) in names {
            let (register, value) = match var.kind {
                BindingKind::Const => (None, const_value.clone()),
                BindingKind::Let | BindingKind::Var => (Some(self.allocate_register(span)?), None),
            };
            let annotation = pattern_annotations.get(&name).cloned().or_else(|| {
                if simple_ident {
                    var.type_ann.clone()
                } else {
                    None
                }
            });
            let symbol_kind = match var.kind {
                BindingKind::Let => SymbolKind::Let,
                BindingKind::Var => SymbolKind::Var,
                BindingKind::Const => SymbolKind::Const,
            };
            self.insert_symbol_current(
                name.clone(),
                Symbol {
                    kind: symbol_kind,
                    register,
                    const_value: value.clone(),
                    annotation: annotation.clone(),
                },
            );
            if let (Some(annotation), Some(register)) = (annotation, register) {
                let boundary = if simple_ident {
                    TypeCheckBoundary::BindingInit
                } else {
                    TypeCheckBoundary::PatternBinding
                };
                self.record_type_check(CompiledTypeCheck {
                    boundary,
                    register: Some(register),
                    annotation,
                    span,
                });
            }
            self.record_binding(CompiledBinding {
                name,
                kind: var.kind,
                mutable,
                register,
                const_value: value,
                initialized_to_nil: var.kind != BindingKind::Const && var.init.is_none(),
                scope_depth,
                fresh_per_iteration: !self.loop_stack.is_empty(),
            });
        }
        Ok(())
    }

    pub(super) fn analyze_assignment(
        &mut self,
        op: AssignOp,
        target: &Expr,
        value: &Expr,
    ) -> Result<(), CompileError> {
        let compound = op != AssignOp::Assign;
        match &target.kind {
            ExprKind::Ident(name) => {
                let symbol = self.resolve_identifier(name, target.span)?;
                self.record_capture(name);
                match symbol.kind {
                    SymbolKind::Var => {}
                    SymbolKind::Let => {
                        return Err(CompileError::syntax(
                            format!("Cannot assign to let binding '{name}'"),
                            target.span,
                        ));
                    }
                    SymbolKind::Const | SymbolKind::Function | SymbolKind::Prelude => {
                        if name == "pcall" && symbol.kind == SymbolKind::Prelude {
                            return Err(CompileError::syntax(
                                "pcall is a compiler intrinsic and cannot be used as a value",
                                target.span,
                            ));
                        }
                        return Err(CompileError::syntax(
                            format!("Cannot assign to const '{name}'"),
                            target.span,
                        ));
                    }
                }
                self.analyze_expr(value)?;
                let value_info = self.compile_expr_info(value)?;
                if let (Some(annotation), Some(register)) =
                    (symbol.annotation.clone(), symbol.register)
                {
                    self.record_type_check(CompiledTypeCheck {
                        boundary: TypeCheckBoundary::BindingAssign,
                        register: Some(register),
                        annotation,
                        span: value.span,
                    });
                }
                let place = CompiledPlace {
                    kind: CompiledPlaceKind::Binding {
                        name: name.clone(),
                        register: symbol.register,
                    },
                    checks_frozen_table: false,
                    checks_array_bounds: false,
                };
                let mut steps = Vec::new();
                if compound {
                    steps.push(AssignmentStep::ReadPlace);
                }
                steps.push(AssignmentStep::EvaluateValue(value_info.clone()));
                if compound {
                    steps.push(AssignmentStep::ApplyCompound(op));
                }
                steps.push(AssignmentStep::WritePlace);
                self.record_assignment(CompiledAssignment {
                    op,
                    place,
                    value: value_info,
                    steps,
                });
                Ok(())
            }
            ExprKind::Index { object, index } => {
                self.analyze_expr(object)?;
                self.analyze_expr(index)?;
                self.analyze_expr(value)?;
                let object_info = self.compile_expr_info(object)?;
                let index_info = self.compile_expr_info(index)?;
                let value_info = self.compile_expr_info(value)?;
                let place = CompiledPlace {
                    kind: CompiledPlaceKind::Index {
                        object: object_info.clone(),
                        index: index_info.clone(),
                    },
                    checks_frozen_table: true,
                    checks_array_bounds: true,
                };
                let mut steps = vec![
                    AssignmentStep::EvaluateBase(object_info),
                    AssignmentStep::EvaluateIndex(index_info),
                ];
                if compound {
                    steps.push(AssignmentStep::ReadPlace);
                }
                steps.push(AssignmentStep::EvaluateValue(value_info.clone()));
                if compound {
                    steps.push(AssignmentStep::ApplyCompound(op));
                }
                steps.push(AssignmentStep::CheckFrozenTable);
                steps.push(AssignmentStep::CheckArrayBounds);
                steps.push(AssignmentStep::WritePlace);
                self.record_assignment(CompiledAssignment {
                    op,
                    place,
                    value: value_info,
                    steps,
                });
                Ok(())
            }
            ExprKind::Field { object, name } => {
                self.analyze_expr(object)?;
                self.analyze_expr(value)?;
                let object_info = self.compile_expr_info(object)?;
                let value_info = self.compile_expr_info(value)?;
                let place = CompiledPlace {
                    kind: CompiledPlaceKind::Field {
                        object: object_info.clone(),
                        name: name.clone(),
                    },
                    checks_frozen_table: true,
                    checks_array_bounds: false,
                };
                let mut steps = vec![AssignmentStep::EvaluateBase(object_info)];
                if compound {
                    steps.push(AssignmentStep::ReadPlace);
                }
                steps.push(AssignmentStep::EvaluateValue(value_info.clone()));
                if compound {
                    steps.push(AssignmentStep::ApplyCompound(op));
                }
                steps.push(AssignmentStep::CheckFrozenTable);
                steps.push(AssignmentStep::WritePlace);
                self.record_assignment(CompiledAssignment {
                    op,
                    place,
                    value: value_info,
                    steps,
                });
                Ok(())
            }
            ExprKind::SelfExpr => Err(CompileError::syntax("Cannot assign to 'self'", target.span)),
            _ => Err(CompileError::syntax(
                "Invalid assignment target",
                target.span,
            )),
        }
    }

    pub(super) fn declare_pattern_symbols(
        &mut self,
        pattern: &Pattern,
    ) -> Result<(), CompileError> {
        validate_pattern(pattern, &self.types)?;
        let mut names = Vec::new();
        collect_pattern_names(pattern, &mut names);
        let mut pattern_annotations = BTreeMap::new();
        collect_pattern_annotations(pattern, &mut pattern_annotations);
        let mut seen = BTreeSet::new();
        for (name, span) in names {
            if !seen.insert(name.clone()) || self.current_scope_contains(&name) {
                return Err(CompileError::syntax(
                    format!("Duplicate binding '{name}' in this scope"),
                    span,
                ));
            }
            let register = self.allocate_register(span)?;
            let annotation = pattern_annotations.get(&name).cloned();
            self.insert_symbol_current(
                name.clone(),
                Symbol {
                    kind: SymbolKind::Let,
                    register: Some(register),
                    const_value: None,
                    annotation: annotation.clone(),
                },
            );
            if let Some(annotation) = annotation {
                self.record_type_check(CompiledTypeCheck {
                    boundary: TypeCheckBoundary::PatternBinding,
                    register: Some(register),
                    annotation,
                    span,
                });
            }
        }
        Ok(())
    }

    pub(super) fn analyze_match_expr(
        &mut self,
        match_expr: &MatchExpr,
    ) -> Result<(), CompileError> {
        if match_expr.arms.is_empty() {
            return Err(CompileError::syntax(
                "match requires at least one arm",
                match_expr.span,
            ));
        }
        self.analyze_expr(&match_expr.subject)?;
        for arm in &match_expr.arms {
            self.push_scope();
            let result: Result<(), CompileError> = (|| {
                self.declare_pattern_symbols(&arm.pattern)?;
                if let Some(guard) = &arm.guard {
                    self.analyze_expr(guard)?;
                }
                match &arm.body {
                    MatchArmBody::Block(block) => self.analyze_block(block),
                    MatchArmBody::Expr(expr) => self.analyze_expr(expr),
                }
            })();
            self.pop_scope();
            result?;
        }
        Ok(())
    }
}

pub(super) fn collect_pattern_names(pattern: &Pattern, names: &mut Vec<(String, Span)>) {
    match &pattern.kind {
        PatternKind::Ident { name, .. } => names.push((name.clone(), pattern.span)),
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
                names.push((name.clone(), pattern.span));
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

fn collect_pattern_annotations(pattern: &Pattern, annotations: &mut BTreeMap<String, TypeExpr>) {
    match &pattern.kind {
        PatternKind::Ident { name, ty } => {
            if let Some(ty) = ty {
                annotations.insert(name.clone(), ty.clone());
            }
        }
        PatternKind::Tuple(elements) => {
            for element in elements {
                collect_pattern_annotations(element, annotations);
            }
        }
        PatternKind::Array { elements, rest } => {
            for element in elements {
                collect_pattern_annotations(element, annotations);
            }
            if let Some(Some(_)) = rest {
                // Rest bindings have no annotation.
            }
        }
        PatternKind::Struct { fields, .. } => {
            for field in fields {
                collect_pattern_annotations(&field.pattern, annotations);
            }
        }
        PatternKind::Enum { payload, .. } => match payload {
            EnumPatternPayload::Unit => {}
            EnumPatternPayload::Tuple(elements) => {
                for element in elements {
                    collect_pattern_annotations(element, annotations);
                }
            }
            EnumPatternPayload::Struct { fields, .. } => {
                for field in fields {
                    collect_pattern_annotations(&field.pattern, annotations);
                }
            }
        },
        PatternKind::Or(alternatives) => {
            for alternative in alternatives {
                collect_pattern_annotations(alternative, annotations);
            }
        }
        PatternKind::Wildcard | PatternKind::Literal(_) => {}
    }
}
