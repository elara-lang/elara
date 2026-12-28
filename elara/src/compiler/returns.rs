use crate::ast::{BindingKind, DeferBody, DeferStmt, Expr, ExprKind, Span};

use super::stmt::collect_pattern_names;
use super::{CompileError, CompiledDefer, CompiledDeferKind, CompiledReturn, Compiler};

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
        let defer_order = self.collect_defers_for_exit(boundary);
        self.record_return(CompiledReturn {
            value: value_info,
            span,
            defer_order,
            direct_call,
            tail_call: false,
        });
        Ok(())
    }

    pub(super) fn analyze_defer(&mut self, defer: &DeferStmt) -> Result<(), CompileError> {
        match &defer.body {
            DeferBody::Block(block) => {
                self.register_defer(CompiledDeferKind::Block, defer.span);
                self.analyze_block(block)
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
                    self.register_defer(CompiledDeferKind::Binding { name }, defer.span);
                }
                Ok(())
            }
        }
    }

    fn register_defer(&mut self, kind: CompiledDeferKind, span: Span) -> u32 {
        let id = self.next_defer_id;
        self.next_defer_id += 1;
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
}
