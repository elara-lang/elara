use std::collections::BTreeSet;

use crate::ast::{
    BindingKind, Block, DeferBody, ElseBranch, EnumPatternPayload, ExportItem, FnDecl, IfExpr,
    ImportKind, ImportStmt, MatchArmBody, MatchExpr, Pattern, PatternKind, Span, Stmt, StmtKind,
    VarDecl,
};

use super::{CompileError, CompiledBinding, Compiler, Symbol, SymbolKind};

impl Compiler {
    pub(super) fn analyze_block(&mut self, block: &Block) -> Result<(), CompileError> {
        self.push_scope();
        let result: Result<(), CompileError> = (|| {
            for statement in &block.statements {
                self.analyze_statement(statement)?;
            }
            Ok(())
        })();
        self.pop_scope();
        result
    }

    pub(super) fn analyze_statement(&mut self, statement: &Stmt) -> Result<(), CompileError> {
        match &statement.kind {
            StmtKind::Type(_) => Ok(()),
            StmtKind::Fn(decl) => self.compile_declared_function(decl),
            StmtKind::Var(var) => self.analyze_var_decl(var),
            StmtKind::Import(import) => {
                self.declare_import(import);
                Ok(())
            }
            StmtKind::Export(export) => match &export.item {
                ExportItem::Type(_) | ExportItem::Names(_) => Ok(()),
                ExportItem::Fn(decl) => self.compile_declared_function(decl),
                ExportItem::Var(var) => self.analyze_var_decl(var),
            },
            StmtKind::Defer(defer) => match &defer.body {
                DeferBody::Block(block) => self.analyze_block(block),
                DeferBody::Var(var) => self.analyze_var_decl(var),
            },
            StmtKind::Return(value) => {
                if let Some(value) = value {
                    self.analyze_expr(value)?;
                }
                Ok(())
            }
            StmtKind::Break | StmtKind::Continue => Ok(()),
            StmtKind::If(if_expr) => self.analyze_if_expr(if_expr),
            StmtKind::While(while_stmt) => {
                self.analyze_expr(&while_stmt.condition)?;
                self.analyze_block(&while_stmt.body)
            }
            StmtKind::Loop(loop_stmt) => self.analyze_block(&loop_stmt.body),
            StmtKind::For(for_stmt) => {
                self.analyze_expr(&for_stmt.iterable)?;
                self.push_scope();
                let result: Result<(), CompileError> = (|| {
                    for pattern in &for_stmt.bindings.patterns {
                        self.declare_pattern_symbols(pattern)?;
                    }
                    self.analyze_block(&for_stmt.body)
                })();
                self.pop_scope();
                result
            }
            StmtKind::Match(match_expr) => self.analyze_match_expr(match_expr),
            StmtKind::Block(block) => self.analyze_block(block),
            StmtKind::Assign { target, value, .. } => self.analyze_assignment(target, value),
            StmtKind::Expr(expr_stmt) => self.analyze_expr(&expr_stmt.expr),
        }
    }

    pub(super) fn compile_declared_function(&mut self, decl: &FnDecl) -> Result<(), CompileError> {
        self.compile_function(
            &decl.name,
            &decl.params,
            &decl.body,
            decl.method_type.as_deref(),
        )
    }

    fn declare_import(&mut self, import: &ImportStmt) {
        match &import.kind {
            ImportKind::Module {
                alias: Some(alias), ..
            } => self.declare_import_symbol(alias),
            ImportKind::Module { alias: None, .. } => {}
            ImportKind::Named { items, .. } => {
                for item in items {
                    let name = item.alias.as_ref().unwrap_or(&item.name);
                    self.declare_import_symbol(name);
                }
            }
        }
    }

    fn declare_import_symbol(&mut self, name: &str) {
        if !self.current_scope_contains(name) {
            self.insert_symbol_current(
                name.to_string(),
                Symbol {
                    kind: SymbolKind::Let,
                    const_value: None,
                },
            );
        }
    }

    pub(super) fn analyze_var_decl(&mut self, var: &VarDecl) -> Result<(), CompileError> {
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
        for (name, span) in names {
            let (register, value) = match var.kind {
                BindingKind::Const => (None, const_value.clone()),
                BindingKind::Let | BindingKind::Var => (Some(self.allocate_register(span)?), None),
            };
            let symbol_kind = match var.kind {
                BindingKind::Let => SymbolKind::Let,
                BindingKind::Var => SymbolKind::Var,
                BindingKind::Const => SymbolKind::Const,
            };
            self.insert_symbol_current(
                name.clone(),
                Symbol {
                    kind: symbol_kind,
                    const_value: value.clone(),
                },
            );
            self.record_binding(CompiledBinding {
                name,
                kind: var.kind,
                mutable,
                register,
                const_value: value,
                initialized_to_nil: var.kind != BindingKind::Const && var.init.is_none(),
            });
        }
        Ok(())
    }

    pub(super) fn analyze_assignment(
        &mut self,
        target: &crate::ast::Expr,
        value: &crate::ast::Expr,
    ) -> Result<(), CompileError> {
        use crate::ast::ExprKind;

        match &target.kind {
            ExprKind::Ident(name) => {
                let symbol = self.resolve_identifier(name, target.span)?;
                match symbol.kind {
                    SymbolKind::Var => {}
                    SymbolKind::Let => {
                        return Err(CompileError::syntax(
                            format!("Cannot assign to let binding '{name}'"),
                            target.span,
                        ));
                    }
                    SymbolKind::Const | SymbolKind::Function | SymbolKind::Prelude => {
                        return Err(CompileError::syntax(
                            format!("Cannot assign to const '{name}'"),
                            target.span,
                        ));
                    }
                }
                self.analyze_expr(value)
            }
            ExprKind::Index { object, index } => {
                self.analyze_expr(object)?;
                self.analyze_expr(index)?;
                self.analyze_expr(value)
            }
            ExprKind::Field { object, .. } => {
                self.analyze_expr(object)?;
                self.analyze_expr(value)
            }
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
        let mut names = Vec::new();
        collect_pattern_names(pattern, &mut names);
        let mut seen = BTreeSet::new();
        for (name, span) in names {
            if !seen.insert(name.clone()) || self.current_scope_contains(&name) {
                return Err(CompileError::syntax(
                    format!("Duplicate binding '{name}' in this scope"),
                    span,
                ));
            }
            self.allocate_register(span)?;
            self.insert_symbol_current(
                name,
                Symbol {
                    kind: SymbolKind::Let,
                    const_value: None,
                },
            );
        }
        Ok(())
    }

    pub(super) fn analyze_match_expr(
        &mut self,
        match_expr: &MatchExpr,
    ) -> Result<(), CompileError> {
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

    pub(super) fn analyze_if_expr(&mut self, if_expr: &IfExpr) -> Result<(), CompileError> {
        self.analyze_expr(&if_expr.condition)?;
        self.analyze_block(&if_expr.then_block)?;
        if let Some(branch) = &if_expr.else_branch {
            match branch.as_ref() {
                ElseBranch::If(nested) => self.analyze_if_expr(nested)?,
                ElseBranch::Block(block) => self.analyze_block(block)?,
            }
        }
        Ok(())
    }
}

fn collect_pattern_names(pattern: &Pattern, names: &mut Vec<(String, Span)>) {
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
