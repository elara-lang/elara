use crate::ast::{Arg, Expr, ExprKind, InterpPart, MapKey, Span};

use super::{
    CallStep, CompileError, CompiledArgument, CompiledCall, CompiledExpr, CompiledExprKind,
    CompiledPcall, Compiler, PcallKind, SymbolKind,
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
                self.record_capture("self");
                Ok(())
            }
            ExprKind::Ident(name) => {
                let symbol = self.resolve_identifier(name, expr.span)?;
                if name == "pcall" && symbol.kind == SymbolKind::Prelude {
                    return Err(pcall_value_error(expr.span));
                }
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
                let intrinsic_pcall = if let ExprKind::Ident(name) = &callee.kind {
                    name == "pcall"
                        && self.resolve_identifier(name, callee.span)?.kind == SymbolKind::Prelude
                } else {
                    false
                };
                if intrinsic_pcall {
                    return self.analyze_pcall_call(args, expr.span);
                }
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
            ExprKind::Function(literal) => self.compile_function(
                "<anonymous>",
                &literal.params,
                &literal.body,
                None,
                literal.return_type.as_ref(),
            ),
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
                if self.current_function.is_none() {
                    return Err(CompileError::syntax("yield outside function", expr.span));
                }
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
                if name == "pcall" && symbol.kind == SymbolKind::Prelude {
                    return Err(pcall_value_error(expr.span));
                }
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
            ExprKind::SelfExpr => {
                if self.current_method.is_none() {
                    return Err(CompileError::syntax(
                        "self is only valid inside a method",
                        expr.span,
                    ));
                }
                CompiledExprKind::Local {
                    name: "self".to_string(),
                    register: Some(0),
                }
            }
            ExprKind::Call { .. } => CompiledExprKind::Call,
            ExprKind::Field { .. } => CompiledExprKind::Field,
            ExprKind::Index { .. } => CompiledExprKind::Index,
            ExprKind::Array(_) => CompiledExprKind::Array,
            ExprKind::Map(_) => CompiledExprKind::Map,
            ExprKind::Tuple(_) => CompiledExprKind::Tuple,
            ExprKind::Yield(_) => CompiledExprKind::Yield,
            _ => CompiledExprKind::Other,
        };
        Ok(CompiledExpr {
            span: expr.span,
            kind,
        })
    }

    fn analyze_pcall_call(&mut self, args: &[Arg], span: Span) -> Result<(), CompileError> {
        if args.is_empty() {
            self.record_pcall(CompiledPcall {
                callee: None,
                arguments: Vec::new(),
                steps: Vec::new(),
                kind: PcallKind::Pcall,
                span,
            });
            return Ok(());
        }

        let first = &args[0];
        self.analyze_expr(&first.expr)?;
        let callee = self.compile_expr_info(&first.expr)?;
        let mut arguments = Vec::with_capacity(args.len().saturating_sub(1));
        let mut steps = Vec::with_capacity(args.len());
        steps.push(CallStep::EvaluateCallee);
        let mut has_spread = first.spread;
        for (index, arg) in args.iter().skip(1).enumerate() {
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
            has_spread |= arg.spread;
        }
        let kind = if has_spread || arguments.len() > 254 {
            PcallKind::PcallArr
        } else {
            PcallKind::Pcall
        };
        self.record_pcall(CompiledPcall {
            callee: Some(callee),
            arguments,
            steps,
            kind,
            span,
        });
        Ok(())
    }
}

fn pcall_value_error(span: Span) -> CompileError {
    CompileError::syntax(
        "pcall is a compiler intrinsic and cannot be used as a value",
        span,
    )
}
