use crate::ast::{BinaryOp, Expr, ExprKind, Literal, Span, UnaryOp};

use super::{CompileError, Compiler, ConstValue, SymbolKind};

impl Compiler {
    pub(super) fn eval_const_expr(&mut self, expr: &Expr) -> Result<ConstValue, CompileError> {
        match &expr.kind {
            ExprKind::Literal(literal) => Ok(literal_value(literal)),
            ExprKind::Ident(name) => {
                let symbol = self.resolve_identifier(name, expr.span)?;
                if symbol.kind == SymbolKind::Const
                    && let Some(value) = symbol.const_value
                {
                    return Ok(value);
                }
                Err(const_initializer_error(expr.span))
            }
            ExprKind::Unary { op, expr: operand } => {
                let value = self.eval_const_expr(operand)?;
                eval_unary(*op, value, expr.span)
            }
            ExprKind::Binary { op, left, right } => {
                let left_value = self.eval_const_expr(left)?;
                let right_value = self.eval_const_expr(right)?;
                eval_binary(*op, left_value, right_value, expr.span)
            }
            ExprKind::Ternary {
                condition,
                then_expr,
                else_expr,
            } => {
                let condition = self.eval_const_expr(condition)?;
                let then_value = self.eval_const_expr(then_expr)?;
                let else_value = self.eval_const_expr(else_expr)?;
                Ok(if condition.is_truthy() {
                    then_value
                } else {
                    else_value
                })
            }
            _ => {
                self.analyze_expr(expr)?;
                Err(const_initializer_error(expr.span))
            }
        }
    }
}

pub(super) fn literal_value(literal: &Literal) -> ConstValue {
    match literal {
        Literal::Nil => ConstValue::Nil,
        Literal::Bool(value) => ConstValue::Bool(*value),
        Literal::Int(value) => ConstValue::Int(*value),
        Literal::Float(value) => ConstValue::Float(*value),
        Literal::String(bytes) => ConstValue::String(String::from_utf8_lossy(bytes).into_owned()),
    }
}

#[must_use]
pub fn fold_constant_expr(expr: &Expr) -> Option<ConstValue> {
    match &expr.kind {
        ExprKind::Literal(literal) => Some(literal_value(literal)),
        ExprKind::Unary { op, expr: operand } => {
            let value = fold_constant_expr(operand)?;
            eval_unary(*op, value, expr.span).ok()
        }
        ExprKind::Binary { op, left, right } => {
            let left_value = fold_constant_expr(left)?;
            match op {
                BinaryOp::And => {
                    if left_value.is_truthy() {
                        fold_constant_expr(right)
                    } else {
                        Some(left_value)
                    }
                }
                BinaryOp::Or => {
                    if left_value.is_truthy() {
                        Some(left_value)
                    } else {
                        fold_constant_expr(right)
                    }
                }
                BinaryOp::NullCoalesce => {
                    if matches!(left_value, ConstValue::Nil) {
                        fold_constant_expr(right)
                    } else {
                        Some(left_value)
                    }
                }
                _ => {
                    let right_value = fold_constant_expr(right)?;
                    eval_binary(*op, left_value, right_value, expr.span).ok()
                }
            }
        }
        ExprKind::Ternary {
            condition,
            then_expr,
            else_expr,
        } => {
            let condition = fold_constant_expr(condition)?;
            if condition.is_truthy() {
                fold_constant_expr(then_expr)
            } else {
                fold_constant_expr(else_expr)
            }
        }
        _ => None,
    }
}

fn const_initializer_error(span: Span) -> CompileError {
    CompileError::syntax("const initializer must be a compile-time constant", span)
}

fn eval_unary(op: UnaryOp, value: ConstValue, span: Span) -> Result<ConstValue, CompileError> {
    match op {
        UnaryOp::Not => Ok(ConstValue::Bool(!value.is_truthy())),
        UnaryOp::Neg => match value {
            ConstValue::Int(value) => Ok(ConstValue::Int(value.wrapping_neg())),
            ConstValue::Float(value) => Ok(ConstValue::Float(-value)),
            _ => Err(const_initializer_error(span)),
        },
        UnaryOp::BitNot => match value {
            ConstValue::Int(value) => Ok(ConstValue::Int(!value)),
            _ => Err(const_initializer_error(span)),
        },
        UnaryOp::Len => match value {
            ConstValue::String(value) => Ok(ConstValue::Int(value.len() as i64)),
            _ => Err(const_initializer_error(span)),
        },
    }
}

fn eval_binary(
    op: BinaryOp,
    left: ConstValue,
    right: ConstValue,
    span: Span,
) -> Result<ConstValue, CompileError> {
    match op {
        BinaryOp::And => Ok(if left.is_truthy() { right } else { left }),
        BinaryOp::Or => Ok(if left.is_truthy() { left } else { right }),
        BinaryOp::NullCoalesce => Ok(if matches!(left, ConstValue::Nil) {
            right
        } else {
            left
        }),
        BinaryOp::Add => eval_add(left, right, span),
        BinaryOp::Sub => eval_arithmetic(left, right, span, |a, b| a.wrapping_sub(b), |a, b| a - b),
        BinaryOp::Mul => eval_arithmetic(left, right, span, |a, b| a.wrapping_mul(b), |a, b| a * b),
        BinaryOp::Div => {
            let Some((left, right)) = numeric_pair(&left, &right) else {
                return Err(const_initializer_error(span));
            };
            if right == 0.0 {
                return Err(const_initializer_error(span));
            }
            Ok(ConstValue::Float(left / right))
        }
        BinaryOp::Mod => match (&left, &right) {
            (ConstValue::Int(left), ConstValue::Int(right)) => {
                if *right == 0 {
                    return Err(const_initializer_error(span));
                }
                Ok(ConstValue::Int(left.wrapping_rem(*right)))
            }
            _ => {
                let Some((left, right)) = numeric_pair(&left, &right) else {
                    return Err(const_initializer_error(span));
                };
                if right == 0.0 {
                    return Err(const_initializer_error(span));
                }
                Ok(ConstValue::Float(left % right))
            }
        },
        BinaryOp::Pow => {
            let Some((left, right)) = numeric_pair(&left, &right) else {
                return Err(const_initializer_error(span));
            };
            Ok(ConstValue::Float(left.powf(right)))
        }
        BinaryOp::Eq => Ok(ConstValue::Bool(const_equal(&left, &right))),
        BinaryOp::Ne => Ok(ConstValue::Bool(!const_equal(&left, &right))),
        BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
            eval_compare(op, &left, &right, span)
        }
        BinaryOp::In => match (&left, &right) {
            (ConstValue::String(needle), ConstValue::String(haystack)) => {
                Ok(ConstValue::Bool(haystack.contains(needle)))
            }
            _ => Err(const_initializer_error(span)),
        },
        BinaryOp::BitAnd | BinaryOp::BitOr | BinaryOp::BitXor | BinaryOp::Shl | BinaryOp::Shr => {
            let (ConstValue::Int(left), ConstValue::Int(right)) = (&left, &right) else {
                return Err(const_initializer_error(span));
            };
            let result = match op {
                BinaryOp::BitAnd => left & right,
                BinaryOp::BitOr => left | right,
                BinaryOp::BitXor => left ^ right,
                BinaryOp::Shl => left.wrapping_shl((right & 63) as u32),
                BinaryOp::Shr => left.wrapping_shr((right & 63) as u32),
                _ => unreachable!(),
            };
            Ok(ConstValue::Int(result))
        }
    }
}

fn eval_add(left: ConstValue, right: ConstValue, span: Span) -> Result<ConstValue, CompileError> {
    match (left, right) {
        (ConstValue::String(mut left), ConstValue::String(right)) => {
            left.push_str(&right);
            Ok(ConstValue::String(left))
        }
        (ConstValue::Int(left), ConstValue::Int(right)) => {
            Ok(ConstValue::Int(left.wrapping_add(right)))
        }
        (left, right) => {
            let Some((left, right)) = numeric_pair(&left, &right) else {
                return Err(const_initializer_error(span));
            };
            Ok(ConstValue::Float(left + right))
        }
    }
}

fn eval_arithmetic(
    left: ConstValue,
    right: ConstValue,
    span: Span,
    integer_op: impl FnOnce(i64, i64) -> i64,
    float_op: impl FnOnce(f64, f64) -> f64,
) -> Result<ConstValue, CompileError> {
    match (left, right) {
        (ConstValue::Int(left), ConstValue::Int(right)) => {
            Ok(ConstValue::Int(integer_op(left, right)))
        }
        (left, right) => {
            let Some((left, right)) = numeric_pair(&left, &right) else {
                return Err(const_initializer_error(span));
            };
            Ok(ConstValue::Float(float_op(left, right)))
        }
    }
}

fn numeric_pair(left: &ConstValue, right: &ConstValue) -> Option<(f64, f64)> {
    Some((left.as_f64()?, right.as_f64()?))
}

fn const_equal(left: &ConstValue, right: &ConstValue) -> bool {
    match (left, right) {
        (ConstValue::Nil, ConstValue::Nil) => true,
        (ConstValue::Bool(left), ConstValue::Bool(right)) => left == right,
        (ConstValue::Int(left), ConstValue::Int(right)) => left == right,
        (ConstValue::String(left), ConstValue::String(right)) => left == right,
        (left, right) => match (left.as_f64(), right.as_f64()) {
            (Some(left), Some(right)) => left == right,
            _ => false,
        },
    }
}

fn eval_compare(
    op: BinaryOp,
    left: &ConstValue,
    right: &ConstValue,
    span: Span,
) -> Result<ConstValue, CompileError> {
    let result = match (left, right) {
        (ConstValue::Int(left), ConstValue::Int(right)) => compare_ordering(op, left.cmp(right)),
        (ConstValue::String(left), ConstValue::String(right)) => {
            compare_ordering(op, left.cmp(right))
        }
        (ConstValue::Bool(left), ConstValue::Bool(right)) => compare_ordering(op, left.cmp(right)),
        (left, right) => {
            let Some((left, right)) = numeric_pair(left, right) else {
                return Err(const_initializer_error(span));
            };
            if left.is_nan() || right.is_nan() {
                return Ok(ConstValue::Bool(false));
            }
            match op {
                BinaryOp::Lt => left < right,
                BinaryOp::Le => left <= right,
                BinaryOp::Gt => left > right,
                BinaryOp::Ge => left >= right,
                _ => unreachable!(),
            }
        }
    };
    Ok(ConstValue::Bool(result))
}

fn compare_ordering(op: BinaryOp, ordering: core::cmp::Ordering) -> bool {
    match op {
        BinaryOp::Lt => ordering.is_lt(),
        BinaryOp::Le => ordering.is_le(),
        BinaryOp::Gt => ordering.is_gt(),
        BinaryOp::Ge => ordering.is_ge(),
        _ => unreachable!(),
    }
}
