use crate::ast::{BinaryOp, Expr, ExprKind, InterpPart, MapKey, UnaryOp};
use crate::types::decl::TypeError;
use crate::types::info::TypeTag;
use crate::types::static_type::StaticType;

use super::TypeChecker;

impl<'a> TypeChecker<'a> {
    pub(super) fn expr_type(&mut self, expr: &Expr) -> Result<StaticType, TypeError> {
        match &expr.kind {
            ExprKind::Literal(literal) => Ok(match literal {
                crate::ast::Literal::Nil => StaticType::Builtin(TypeTag::Nil),
                crate::ast::Literal::Bool(_) => StaticType::Builtin(TypeTag::Bool),
                crate::ast::Literal::Int(_) => StaticType::Builtin(TypeTag::Int),
                crate::ast::Literal::Float(_) => StaticType::Builtin(TypeTag::Float),
                crate::ast::Literal::String(_) => StaticType::Builtin(TypeTag::String),
            }),
            ExprKind::Ident(name) => Ok(self.lookup_variable(name)),
            ExprKind::SelfExpr => Ok(StaticType::Any),
            ExprKind::Unary { op, expr: operand } => {
                let operand_type = self.expr_type(operand)?;
                Ok(unary_result(*op, &operand_type))
            }
            ExprKind::Binary { op, left, right } => {
                let left_type = self.expr_type(left)?;
                let right_type = self.expr_type(right)?;
                Ok(binary_result(*op, &left_type, &right_type))
            }
            ExprKind::Assign { target, value, .. } => {
                let _ = self.expr_type(target)?;
                self.expr_type(value)
            }
            ExprKind::Ternary {
                condition,
                then_expr,
                else_expr,
            } => {
                let _ = self.expr_type(condition)?;
                let then_type = self.expr_type(then_expr)?;
                let else_type = self.expr_type(else_expr)?;
                if then_type == else_type {
                    Ok(then_type)
                } else {
                    Ok(StaticType::Any)
                }
            }
            ExprKind::Range {
                start, end, step, ..
            } => {
                let _ = self.expr_type(start)?;
                let _ = self.expr_type(end)?;
                if let Some(step) = step {
                    let _ = self.expr_type(step)?;
                }
                Ok(StaticType::Any)
            }
            ExprKind::Call { callee, args } => {
                if let ExprKind::Ident(name) = &callee.kind
                    && let Some(signature) = self.functions.get(name).cloned()
                {
                    for (index, arg) in args.iter().enumerate() {
                        let actual = self.expr_type(&arg.expr)?;
                        if !arg.spread
                            && let Some(expected) = signature.params.get(index)
                        {
                            self.check_assignable(expected, &actual, arg.span)?;
                        }
                    }
                    return Ok(signature.return_type);
                }
                let _ = self.expr_type(callee)?;
                for arg in args {
                    let _ = self.expr_type(&arg.expr)?;
                }
                Ok(StaticType::Any)
            }
            ExprKind::Index { object, index } => {
                let _ = self.expr_type(object)?;
                let _ = self.expr_type(index)?;
                Ok(StaticType::Any)
            }
            ExprKind::Field { object, name } => {
                let object_type = self.expr_type(object)?;
                if let StaticType::Struct(struct_name) = object_type
                    && let Some(ty) = self.struct_field_type(&struct_name, name)?
                {
                    return Ok(ty);
                }
                Ok(StaticType::Any)
            }
            ExprKind::MethodCall { object, args, .. } => {
                let _ = self.expr_type(object)?;
                for arg in args {
                    let _ = self.expr_type(&arg.expr)?;
                }
                Ok(StaticType::Any)
            }
            ExprKind::Array(args) => {
                for arg in args {
                    let _ = self.expr_type(&arg.expr)?;
                }
                Ok(StaticType::Builtin(TypeTag::Array))
            }
            ExprKind::Map(entries) => {
                for entry in entries {
                    if let MapKey::Computed(key) = &entry.key {
                        let _ = self.expr_type(key)?;
                    }
                    let _ = self.expr_type(&entry.value)?;
                }
                Ok(StaticType::Builtin(TypeTag::Table))
            }
            ExprKind::StructLiteral { type_name, fields } => {
                for field in fields {
                    let actual = self.expr_type(&field.value)?;
                    if let Some(expected) = self.struct_field_type(type_name, &field.name)? {
                        self.check_assignable(&expected, &actual, field.value.span)?;
                    }
                }
                Ok(StaticType::Struct(type_name.clone()))
            }
            ExprKind::EnumConstructor {
                type_name,
                variant,
                args,
            } => {
                if let Some(expected_fields) = self.enum_variant_fields(type_name, variant)? {
                    if args.len() != expected_fields.len() {
                        return Err(TypeError::new(
                            format!(
                                "Variant '{}' expects {} fields, got {}",
                                variant,
                                expected_fields.len(),
                                args.len()
                            ),
                            expr.span,
                        ));
                    }
                    for (arg, expected) in args.iter().zip(&expected_fields) {
                        let actual = self.expr_type(&arg.expr)?;
                        if !arg.spread {
                            self.check_assignable(expected, &actual, arg.span)?;
                        }
                    }
                } else {
                    for arg in args {
                        let _ = self.expr_type(&arg.expr)?;
                    }
                }
                Ok(StaticType::Enum(type_name.clone()))
            }
            ExprKind::Function(literal) => {
                self.check_function_literal(literal)?;
                Ok(StaticType::Builtin(TypeTag::Function))
            }
            ExprKind::If(if_expr) => self.check_if_type(if_expr),
            ExprKind::Match(match_expr) => self.check_match_type(match_expr),
            ExprKind::Block(block) => self.check_block_type(block),
            ExprKind::Tuple(elements) => {
                let mut types = Vec::with_capacity(elements.len());
                for element in elements {
                    types.push(self.expr_type(element)?);
                }
                Ok(StaticType::Tuple(types))
            }
            ExprKind::Yield(value) => {
                if let Some(value) = value {
                    let _ = self.expr_type(value)?;
                }
                Ok(StaticType::Any)
            }
            ExprKind::InterpString(parts) => {
                for part in parts {
                    if let InterpPart::Expr(inner) = part {
                        let _ = self.expr_type(inner)?;
                    }
                }
                Ok(StaticType::Builtin(TypeTag::String))
            }
        }
    }
}

fn unary_result(op: UnaryOp, operand: &StaticType) -> StaticType {
    match op {
        UnaryOp::Not => StaticType::Builtin(TypeTag::Bool),
        UnaryOp::Neg => match operand {
            StaticType::Builtin(TypeTag::Int) => StaticType::Builtin(TypeTag::Int),
            StaticType::Builtin(TypeTag::Float) => StaticType::Builtin(TypeTag::Float),
            _ => StaticType::Any,
        },
        UnaryOp::BitNot => match operand {
            StaticType::Builtin(TypeTag::Int) => StaticType::Builtin(TypeTag::Int),
            _ => StaticType::Any,
        },
        UnaryOp::Len => match operand {
            StaticType::Builtin(TypeTag::String | TypeTag::Array | TypeTag::Table) => {
                StaticType::Builtin(TypeTag::Int)
            }
            _ => StaticType::Any,
        },
    }
}

fn binary_result(op: BinaryOp, left: &StaticType, right: &StaticType) -> StaticType {
    use BinaryOp::{
        Add, And, BitAnd, BitOr, BitXor, Div, Eq, Ge, Gt, In, Le, Lt, Mod, Mul, Ne, NullCoalesce,
        Or, Pow, Shl, Shr, Sub,
    };
    use TypeTag::{Bool, Float, Int, String};

    match op {
        Eq | Ne | Lt | Le | Gt | Ge | In => StaticType::Builtin(Bool),
        And | Or | NullCoalesce => {
            if left == right {
                left.clone()
            } else {
                StaticType::Any
            }
        }
        Add => match (left, right) {
            (StaticType::Builtin(String), StaticType::Builtin(String)) => {
                StaticType::Builtin(String)
            }
            (StaticType::Builtin(Int), StaticType::Builtin(Int)) => StaticType::Builtin(Int),
            (StaticType::Builtin(Int | Float), StaticType::Builtin(Int | Float)) => {
                StaticType::Builtin(Float)
            }
            _ => StaticType::Any,
        },
        Sub | Mul | Mod => match (left, right) {
            (StaticType::Builtin(Int), StaticType::Builtin(Int)) => StaticType::Builtin(Int),
            (StaticType::Builtin(Int | Float), StaticType::Builtin(Int | Float)) => {
                StaticType::Builtin(Float)
            }
            _ => StaticType::Any,
        },
        Div | Pow => match (left, right) {
            (StaticType::Builtin(Int | Float), StaticType::Builtin(Int | Float)) => {
                StaticType::Builtin(Float)
            }
            _ => StaticType::Any,
        },
        BitAnd | BitOr | BitXor | Shl | Shr => match (left, right) {
            (StaticType::Builtin(Int), StaticType::Builtin(Int)) => StaticType::Builtin(Int),
            _ => StaticType::Any,
        },
    }
}
