use crate::ast::{Expr, ExprKind, InterpPart, MapKey};

use super::{
    CallStep, CompileError, CompiledArgument, CompiledCall, CompiledExpr, CompiledExprKind,
    Compiler, SymbolKind,
};

impl Compiler {
    pub(super) fn analyze_expr(&mut self, expr: &Expr) -> Result<(), CompileError> {
        match &expr.kind {
            ExprKind::Literal(_) => Ok(()),
            ExprKind::SelfExpr => {
                if self.current_method.is_none() {
                    return Err(CompileError::syntax(
                        "self is only valid inside a method",
                        expr.span,
                    ));
                }
                Ok(())
            }
            ExprKind::Ident(name) => {
                let _ = self.resolve_identifier(name, expr.span)?;
                self.record_capture(name);
                Ok(())
            }
            ExprKind::Unary { expr: operand, .. } => self.analyze_expr(operand),
            ExprKind::Binary { left, right, .. } => {
                self.analyze_expr(left)?;
                self.analyze_expr(right)
            }
            ExprKind::Assign { op, target, value } => self.analyze_assignment(*op, target, value),
            ExprKind::Ternary {
                condition,
                then_expr,
                else_expr,
            } => {
                self.analyze_expr(condition)?;
                self.analyze_expr(then_expr)?;
                self.analyze_expr(else_expr)
            }
            ExprKind::Range {
                start, end, step, ..
            } => {
                self.analyze_expr(start)?;
                self.analyze_expr(end)?;
                if let Some(step) = step {
                    self.analyze_expr(step)?;
                }
                Ok(())
            }
            ExprKind::Call { callee, args } => {
                self.analyze_expr(callee)?;
                let callee_info = self.compile_expr_info(callee)?;
                let mut arguments = Vec::with_capacity(args.len());
                let mut steps = Vec::with_capacity(args.len() + 1);
                steps.push(CallStep::EvaluateCallee);
                for (index, arg) in args.iter().enumerate() {
                    self.analyze_expr(&arg.expr)?;
                    let info = self.compile_expr_info(&arg.expr)?;
                    arguments.push(CompiledArgument {
                        expr: info,
                        spread: arg.spread,
                    });
                    steps.push(CallStep::EvaluateArgument {
                        index,
                        spread: arg.spread,
                    });
                }
                self.record_call(CompiledCall {
                    callee: callee_info,
                    arguments,
                    steps,
                });
                Ok(())
            }
            ExprKind::Index { object, index } => {
                self.analyze_expr(object)?;
                self.analyze_expr(index)
            }
            ExprKind::Field { object, .. } => self.analyze_expr(object),
            ExprKind::MethodCall { object, args, .. } => {
                self.analyze_expr(object)?;
                for arg in args {
                    self.analyze_expr(&arg.expr)?;
                }
                Ok(())
            }
            ExprKind::Array(args) => {
                for arg in args {
                    self.analyze_expr(&arg.expr)?;
                }
                Ok(())
            }
            ExprKind::Map(entries) => {
                for entry in entries {
                    if let MapKey::Computed(key) = &entry.key {
                        self.analyze_expr(key)?;
                    }
                    self.analyze_expr(&entry.value)?;
                }
                Ok(())
            }
            ExprKind::StructLiteral { fields, .. } => {
                for field in fields {
                    self.analyze_expr(&field.value)?;
                }
                Ok(())
            }
            ExprKind::EnumConstructor { args, .. } => {
                for arg in args {
                    self.analyze_expr(&arg.expr)?;
                }
                Ok(())
            }
            ExprKind::Function(literal) => {
                self.compile_function("<anonymous>", &literal.params, &literal.body, None)
            }
            ExprKind::If(if_expr) => self.analyze_if_expr(if_expr),
            ExprKind::Match(match_expr) => self.analyze_match_expr(match_expr),
            ExprKind::Block(block) => self.analyze_block(block),
            ExprKind::Tuple(elements) => {
                for element in elements {
                    self.analyze_expr(element)?;
                }
                Ok(())
            }
            ExprKind::Yield(value) => {
                if let Some(value) = value {
                    self.analyze_expr(value)?;
                }
                Ok(())
            }
            ExprKind::InterpString(parts) => {
                for part in parts {
                    if let InterpPart::Expr(inner) = part {
                        self.analyze_expr(inner)?;
                    }
                }
                Ok(())
            }
        }
    }

    pub(super) fn compile_expr_info(&self, expr: &Expr) -> Result<CompiledExpr, CompileError> {
        let kind = match &expr.kind {
            ExprKind::Literal(literal) => {
                CompiledExprKind::Literal(super::folding::literal_value(literal))
            }
            ExprKind::Ident(name) => {
                let symbol = self.resolve_identifier(name, expr.span)?;
                match symbol.kind {
                    SymbolKind::Const => match symbol.const_value {
                        Some(value) => CompiledExprKind::Const(value),
                        None => CompiledExprKind::Other,
                    },
                    SymbolKind::Let | SymbolKind::Var => CompiledExprKind::Local {
                        name: name.clone(),
                        register: symbol.register,
                    },
                    SymbolKind::Function | SymbolKind::Prelude => CompiledExprKind::Other,
                }
            }
            ExprKind::Call { .. } => CompiledExprKind::Call,
            ExprKind::Field { .. } => CompiledExprKind::Field,
            ExprKind::Index { .. } => CompiledExprKind::Index,
            ExprKind::Array(_) => CompiledExprKind::Array,
            ExprKind::Map(_) => CompiledExprKind::Map,
            ExprKind::Tuple(_) => CompiledExprKind::Tuple,
            _ => CompiledExprKind::Other,
        };
        Ok(CompiledExpr {
            span: expr.span,
            kind,
        })
    }
}
