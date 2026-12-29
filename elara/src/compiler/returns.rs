use crate::ast::{BindingKind, DeferBody, DeferStmt, Expr, ExprKind, FnBody, FnParams, Span};

use super::stmt::collect_pattern_names;
use super::{
    CompileError, CompiledClose, CompiledDefer, CompiledDeferKind, CompiledExprKind,
    CompiledReturn, CompiledTypeCheck, Compiler, TypeCheckBoundary,
};

impl Compiler {
    pub(super) fn analyze_return(
        &mut self,
        span: Span,
        value: Option<&Expr>,
    ) -> Result<(), CompileError> {
        let Some(boundary) = self.current_function_scope else {
            return Err(CompileError::syntax("return outside function", span));
        };
        let value_info = match value {
            Some(expr) => {
                self.analyze_expr(expr)?;
                Some(self.compile_expr_info(expr)?)
            }
            None => None,
        };
        let direct_call = value.is_some_and(|expr| {
            matches!(
                expr.kind,
                ExprKind::Call { .. } | ExprKind::MethodCall { .. }
            )
        });
        if let Some(annotation) = self.current_return_annotation.clone() {
            let register = value_info.as_ref().and_then(|info| match &info.kind {
                CompiledExprKind::Local { register, .. } => *register,
                _ => None,
            });
            self.record_type_check(CompiledTypeCheck {
                boundary: TypeCheckBoundary::FunctionReturn,
                register,
                annotation,
                span,
            });
        }
        let defer_order = self.collect_defers_for_exit(boundary);
        let close_register = self.first_register_for_defers(&defer_order);
        self.record_return(CompiledReturn {
            value: value_info,
            span,
            defer_order,
            close_register,
            direct_call,
            tail_call: false,
        });
        Ok(())
    }

    pub(super) fn analyze_defer(&mut self, defer: &DeferStmt) -> Result<(), CompileError> {
        match &defer.body {
            DeferBody::Block(block) => {
                let id = self.next_defer_id;
                self.next_defer_id += 1;
                let function = format!("<defer:{id}>");
                let register = self.allocate_register(defer.span)?;
                let params = FnParams {
                    params: Vec::new(),
                    variadic: None,
                    span: defer.span,
                };
                let body = FnBody::Block(block.clone());
                self.compile_function(&function, &params, &body, None, None)?;
                self.register_defer_with_id(
                    id,
                    CompiledDeferKind::Block { function, register },
                    defer.span,
                );
                Ok(())
            }
            DeferBody::Var(var) => {
                if var.kind == BindingKind::Const {
                    return Err(CompileError::syntax(
                        "defer requires let or var binding",
                        defer.span,
                    ));
                }
                self.analyze_var_decl(var)?;
                let mut names = Vec::new();
                collect_pattern_names(&var.pattern, &mut names);
                for (name, _) in names {
                    let register = self.lookup_symbol(&name).and_then(|symbol| symbol.register);
                    self.register_defer(CompiledDeferKind::Close { name, register }, defer.span);
                }
                Ok(())
            }
        }
    }

    fn register_defer(&mut self, kind: CompiledDeferKind, span: Span) -> u32 {
        let id = self.next_defer_id;
        self.next_defer_id += 1;
        self.register_defer_with_id(id, kind, span);
        id
    }

    fn register_defer_with_id(&mut self, id: u32, kind: CompiledDeferKind, span: Span) -> u32 {
        self.record_defer(CompiledDefer { id, kind, span });
        if let Some(scope) = self.scopes.last_mut() {
            scope.defers.push(id);
        }
        id
    }

    pub(super) fn collect_defers_for_exit(&self, boundary: usize) -> Vec<u32> {
        if boundary >= self.scopes.len() {
            return Vec::new();
        }
        let mut order = Vec::new();
        for scope in self.scopes[boundary..].iter().rev() {
            for id in scope.defers.iter().rev() {
                order.push(*id);
            }
        }
        order
    }

    pub(super) fn first_register_for_defers(&self, ids: &[u32]) -> Option<u8> {
        let defers = if let Some(index) = self.current_function {
            &self.functions[index].defers
        } else {
            &self.module_defers
        };
        ids.iter()
            .filter_map(|id| {
                defers
                    .iter()
                    .find(|defer| defer.id == *id)
                    .and_then(|defer| defer_register(&defer.kind))
            })
            .min()
    }

    pub(super) fn record_scope_close(
        &mut self,
        span: Span,
        loop_id: Option<u32>,
        per_iteration: bool,
    ) {
        let Some(scope) = self.scopes.last() else {
            return;
        };
        let defer_order: Vec<u32> = scope.defers.iter().rev().copied().collect();
        if defer_order.is_empty() {
            return;
        }
        let first_register = self.first_register_for_defers(&defer_order);
        self.record_close(CompiledClose {
            first_register,
            defer_order,
            span,
            loop_id,
            per_iteration,
        });
    }
}

fn defer_register(kind: &CompiledDeferKind) -> Option<u8> {
    match kind {
        CompiledDeferKind::Block { register, .. } => Some(*register),
        CompiledDeferKind::Close { register, .. } => *register,
    }
}
