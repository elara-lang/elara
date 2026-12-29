use crate::ast::{ExprKind, ForStmt, LoopStmt, Pattern, PatternKind, Span, WhileStmt};

use super::if_expr::truthiness_of;
use super::stmt::collect_pattern_names;
use super::{
    CompileError, CompiledIterableBinding, CompiledIterableBindings, CompiledLoop,
    CompiledLoopControl, CompiledLoopKind, CompiledRangeBinding, Compiler, LoopControlKind, Symbol,
    SymbolKind,
};

impl Compiler {
    pub(super) fn analyze_while(&mut self, while_stmt: &WhileStmt) -> Result<(), CompileError> {
        self.analyze_expr(&while_stmt.condition)?;
        let condition = self.compile_expr_info(&while_stmt.condition)?;
        let truthiness = truthiness_of(&condition.kind);
        let _ = self.enter_loop(
            CompiledLoopKind::While {
                condition,
                truthiness,
            },
            while_stmt.span,
        );
        let result = self.analyze_block(&while_stmt.body);
        self.loop_stack.pop();
        self.loop_scope_stack.pop();
        result
    }

    pub(super) fn analyze_loop(&mut self, loop_stmt: &LoopStmt) -> Result<(), CompileError> {
        let _ = self.enter_loop(CompiledLoopKind::Loop, loop_stmt.span);
        let result = self.analyze_block(&loop_stmt.body);
        self.loop_stack.pop();
        self.loop_scope_stack.pop();
        result
    }

    pub(super) fn analyze_range_for(&mut self, for_stmt: &ForStmt) -> Result<(), CompileError> {
        let ExprKind::Range {
            start,
            end,
            inclusive,
            step,
        } = &for_stmt.iterable.kind
        else {
            return Err(CompileError::syntax(
                "Range loop requires a range iterator",
                for_stmt.span,
            ));
        };
        self.analyze_expr(start)?;
        let start_info = self.compile_expr_info(start)?;
        self.analyze_expr(end)?;
        let end_info = self.compile_expr_info(end)?;
        let step_info = match step {
            Some(step) => {
                self.analyze_expr(step)?;
                Some(self.compile_expr_info(step)?)
            }
            None => None,
        };
        let inclusive = *inclusive;
        self.push_scope();
        let result: Result<(), CompileError> = (|| {
            let binding = self.declare_range_binding(&for_stmt.bindings.patterns, for_stmt.span)?;
            let _ = self.enter_loop(
                CompiledLoopKind::Range {
                    start: start_info,
                    end: end_info,
                    step: step_info,
                    inclusive,
                    binding,
                },
                for_stmt.span,
            );
            let body_result = self.analyze_block(&for_stmt.body);
            self.loop_stack.pop();
            self.loop_scope_stack.pop();
            body_result
        })();
        self.pop_scope();
        result
    }

    pub(super) fn analyze_iterable_for(&mut self, for_stmt: &ForStmt) -> Result<(), CompileError> {
        self.analyze_expr(&for_stmt.iterable)?;
        let iterable = self.compile_expr_info(&for_stmt.iterable)?;
        self.push_scope();
        let result: Result<(), CompileError> = (|| {
            let bindings = match for_stmt.bindings.patterns.as_slice() {
                [value] => CompiledIterableBindings::Single(self.declare_iterable_pattern(value)?),
                [key, value] => CompiledIterableBindings::KeyValue {
                    key: self.declare_iterable_pattern(key)?,
                    value: self.declare_iterable_pattern(value)?,
                },
                _ => {
                    return Err(CompileError::syntax(
                        "for loop expects one or two bindings",
                        for_stmt.bindings.span,
                    ));
                }
            };
            let _ = self.enter_loop(
                CompiledLoopKind::Iterable {
                    iterable,
                    bindings,
                    checks_array_mutation: true,
                    checks_table_mutation: true,
                },
                for_stmt.span,
            );
            let body_result = self.analyze_block(&for_stmt.body);
            self.loop_stack.pop();
            self.loop_scope_stack.pop();
            body_result
        })();
        self.pop_scope();
        result
    }

    pub(super) fn analyze_break(&mut self, span: Span) -> Result<(), CompileError> {
        self.record_loop_transfer(LoopControlKind::Break, span, "break outside loop")
    }

    pub(super) fn analyze_continue(&mut self, span: Span) -> Result<(), CompileError> {
        self.record_loop_transfer(LoopControlKind::Continue, span, "continue outside loop")
    }

    fn enter_loop(&mut self, kind: CompiledLoopKind, span: Span) -> u32 {
        let id = self.next_loop_id;
        self.next_loop_id += 1;
        let parent = self.loop_stack.last().copied();
        self.record_loop(CompiledLoop {
            id,
            parent,
            kind,
            span,
        });
        self.loop_stack.push(id);
        self.loop_scope_stack.push(self.scopes.len());
        id
    }

    fn record_loop_transfer(
        &mut self,
        kind: LoopControlKind,
        span: Span,
        outside_message: &str,
    ) -> Result<(), CompileError> {
        let Some(target_loop) = self.loop_stack.last().copied() else {
            return Err(CompileError::syntax(outside_message, span));
        };
        let defer_order = self
            .loop_scope_stack
            .last()
            .map(|boundary| self.collect_defers_for_exit(*boundary))
            .unwrap_or_default();
        let close_register = self.first_register_for_defers(&defer_order);
        self.record_loop_control(CompiledLoopControl {
            kind,
            target_loop,
            span,
            defer_order,
            close_register,
        });
        Ok(())
    }

    fn declare_iterable_pattern(
        &mut self,
        pattern: &Pattern,
    ) -> Result<Vec<CompiledIterableBinding>, CompileError> {
        super::validate_pattern(pattern, &self.types)?;
        let mut names = Vec::new();
        collect_pattern_names(pattern, &mut names);
        let mut seen = std::collections::BTreeSet::new();
        let mut bindings = Vec::with_capacity(names.len());
        for (name, span) in names {
            if !seen.insert(name.clone()) || self.current_scope_contains(&name) {
                return Err(CompileError::syntax(
                    format!("Duplicate binding '{name}' in this scope"),
                    span,
                ));
            }
            let register = self.allocate_register(span)?;
            self.insert_symbol_current(
                name.clone(),
                Symbol {
                    kind: SymbolKind::Let,
                    register: Some(register),
                    const_value: None,
                    annotation: None,
                },
            );
            bindings.push(CompiledIterableBinding {
                name,
                register: Some(register),
                mutable: false,
                fresh_per_iteration: true,
            });
        }
        Ok(bindings)
    }

    fn declare_range_binding(
        &mut self,
        patterns: &[Pattern],
        fallback_span: Span,
    ) -> Result<CompiledRangeBinding, CompileError> {
        let [pattern] = patterns else {
            return Err(CompileError::syntax(
                "Range loop variable must be an identifier",
                fallback_span,
            ));
        };
        let PatternKind::Ident { name, ty } = &pattern.kind else {
            return Err(CompileError::syntax(
                "Range loop variable must be an identifier",
                pattern.span,
            ));
        };
        if self.current_scope_contains(name) {
            return Err(CompileError::syntax(
                format!("Duplicate binding '{name}' in this scope"),
                pattern.span,
            ));
        }
        let register = self.allocate_register(pattern.span)?;
        self.insert_symbol_current(
            name.clone(),
            Symbol {
                kind: SymbolKind::Let,
                register: Some(register),
                const_value: None,
                annotation: ty.clone(),
            },
        );
        Ok(CompiledRangeBinding {
            name: name.clone(),
            register: Some(register),
            mutable: false,
            fresh_per_iteration: true,
        })
    }
}
