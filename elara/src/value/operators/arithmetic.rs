use crate::ast::{BinaryOp, UnaryOp};

use crate::value::{ObjString, ObjType, Value, metamethods};

use super::{
    OperatorContext, OperatorError, OperatorInvoker, binary_error, integer, string, unary_error,
};

fn number_f64(value: Value) -> Option<f64> {
    if value.is_int() {
        value.to_i64().map(|integer| integer as f64)
    } else if value.is_float() {
        Some(value.as_f64())
    } else {
        None
    }
}

fn metamethod(left: Value, right: Value, name: &str) -> Option<(Value, [Value; 2])> {
    metamethods::binary_metamethod(left, right, name)
}

fn metamethod_name(op: BinaryOp) -> &'static str {
    match op {
        BinaryOp::Add => "__add",
        BinaryOp::Sub => "__sub",
        BinaryOp::Mul => "__mul",
        BinaryOp::Div => "__div",
        BinaryOp::Mod => "__mod",
        BinaryOp::Pow => "__pow",
        _ => unreachable!(),
    }
}

fn add(
    left: Value,
    right: Value,
    context: &mut OperatorContext<'_>,
    invoke: &mut OperatorInvoker<'_>,
) -> Result<Value, OperatorError> {
    if left.is_int() && right.is_int() {
        let (Some(left), Some(right)) = (left.to_i64(), right.to_i64()) else {
            return Err(binary_error(BinaryOp::Add, left, right));
        };
        return integer(context, left.wrapping_add(right));
    }
    if left.is_number() && right.is_number() {
        let (Some(left), Some(right)) = (number_f64(left), number_f64(right)) else {
            return Err(binary_error(BinaryOp::Add, left, right));
        };
        return Ok(Value::from_f64(left + right));
    }
    if left.is_obj_type(ObjType::String) && right.is_obj_type(ObjType::String) {
        // SAFETY: Both values are tagged ObjType::String and point to live
        // immutable ObjString objects.
        let bytes = unsafe {
            let left = (*left.as_obj().cast::<ObjString>()).as_bytes();
            let right = (*right.as_obj().cast::<ObjString>()).as_bytes();
            let mut bytes = Vec::with_capacity(left.len() + right.len());
            bytes.extend_from_slice(left);
            bytes.extend_from_slice(right);
            bytes
        };
        return string(context, &bytes);
    }
    if let Some((metamethod, args)) = metamethod(left, right, "__add") {
        return invoke(metamethod, &args);
    }
    Err(binary_error(BinaryOp::Add, left, right))
}

fn arithmetic(
    op: BinaryOp,
    left: Value,
    right: Value,
    context: &mut OperatorContext<'_>,
    invoke: &mut OperatorInvoker<'_>,
    int_op: impl FnOnce(i64, i64) -> i64,
    float_op: impl FnOnce(f64, f64) -> f64,
) -> Result<Value, OperatorError> {
    if left.is_int() && right.is_int() {
        let (Some(left), Some(right)) = (left.to_i64(), right.to_i64()) else {
            return Err(binary_error(op, left, right));
        };
        return integer(context, int_op(left, right));
    }
    if left.is_number() && right.is_number() {
        let (Some(left), Some(right)) = (number_f64(left), number_f64(right)) else {
            return Err(binary_error(op, left, right));
        };
        return Ok(Value::from_f64(float_op(left, right)));
    }
    if let Some((metamethod, args)) = metamethod(left, right, metamethod_name(op)) {
        return invoke(metamethod, &args);
    }
    Err(binary_error(op, left, right))
}

fn div(
    left: Value,
    right: Value,
    invoke: &mut OperatorInvoker<'_>,
) -> Result<Value, OperatorError> {
    if left.is_number() && right.is_number() {
        let (Some(left), Some(right)) = (number_f64(left), number_f64(right)) else {
            return Err(binary_error(BinaryOp::Div, left, right));
        };
        return Ok(Value::from_f64(left / right));
    }
    if let Some((metamethod, args)) = metamethod(left, right, "__div") {
        return invoke(metamethod, &args);
    }
    Err(binary_error(BinaryOp::Div, left, right))
}

fn modulo(
    left: Value,
    right: Value,
    context: &mut OperatorContext<'_>,
    invoke: &mut OperatorInvoker<'_>,
) -> Result<Value, OperatorError> {
    if left.is_int() && right.is_int() {
        let (Some(left), Some(right)) = (left.to_i64(), right.to_i64()) else {
            return Err(binary_error(BinaryOp::Mod, left, right));
        };
        if right == 0 {
            return Err(OperatorError::runtime("Modulo by zero"));
        }
        return integer(context, left.wrapping_rem(right));
    }
    if left.is_number() && right.is_number() {
        let (Some(left), Some(right)) = (number_f64(left), number_f64(right)) else {
            return Err(binary_error(BinaryOp::Mod, left, right));
        };
        if right == 0.0 {
            return Err(OperatorError::runtime("Modulo by zero"));
        }
        return Ok(Value::from_f64(left % right));
    }
    if let Some((metamethod, args)) = metamethod(left, right, "__mod") {
        return invoke(metamethod, &args);
    }
    Err(binary_error(BinaryOp::Mod, left, right))
}

fn pow(
    left: Value,
    right: Value,
    invoke: &mut OperatorInvoker<'_>,
) -> Result<Value, OperatorError> {
    if left.is_number() && right.is_number() {
        let (Some(left), Some(right)) = (number_f64(left), number_f64(right)) else {
            return Err(binary_error(BinaryOp::Pow, left, right));
        };
        return Ok(Value::from_f64(left.powf(right)));
    }
    if let Some((metamethod, args)) = metamethod(left, right, "__pow") {
        return invoke(metamethod, &args);
    }
    Err(binary_error(BinaryOp::Pow, left, right))
}

fn bitwise(
    op: BinaryOp,
    left: Value,
    right: Value,
    context: &mut OperatorContext<'_>,
) -> Result<Value, OperatorError> {
    if !left.is_int() || !right.is_int() {
        return Err(binary_error(op, left, right));
    }
    let (Some(left), Some(right)) = (left.to_i64(), right.to_i64()) else {
        return Err(binary_error(op, left, right));
    };
    let result = match op {
        BinaryOp::BitAnd => left & right,
        BinaryOp::BitOr => left | right,
        BinaryOp::BitXor => left ^ right,
        BinaryOp::Shl => left.wrapping_shl((right & 63) as u32),
        BinaryOp::Shr => left.wrapping_shr((right & 63) as u32),
        _ => unreachable!(),
    };
    integer(context, result)
}

pub(super) fn binary(
    op: BinaryOp,
    left: Value,
    right: Value,
    context: &mut OperatorContext<'_>,
    invoke: &mut OperatorInvoker<'_>,
) -> Result<Value, OperatorError> {
    match op {
        BinaryOp::Add => add(left, right, context, invoke),
        BinaryOp::Sub => arithmetic(
            op,
            left,
            right,
            context,
            invoke,
            |left, right| left.wrapping_sub(right),
            |left, right| left - right,
        ),
        BinaryOp::Mul => arithmetic(
            op,
            left,
            right,
            context,
            invoke,
            |left, right| left.wrapping_mul(right),
            |left, right| left * right,
        ),
        BinaryOp::Div => div(left, right, invoke),
        BinaryOp::Mod => modulo(left, right, context, invoke),
        BinaryOp::Pow => pow(left, right, invoke),
        BinaryOp::BitAnd | BinaryOp::BitOr | BinaryOp::BitXor | BinaryOp::Shl | BinaryOp::Shr => {
            bitwise(op, left, right, context)
        }
        _ => unreachable!(),
    }
}

pub(super) fn neg(
    value: Value,
    context: &mut OperatorContext<'_>,
    invoke: &mut OperatorInvoker<'_>,
) -> Result<Value, OperatorError> {
    if value.is_int() {
        let Some(value) = value.to_i64() else {
            return Err(unary_error(UnaryOp::Neg, value));
        };
        return integer(context, value.wrapping_neg());
    }
    if value.is_float() {
        return Ok(Value::from_f64(-value.as_f64()));
    }
    if let Some(metamethod) = metamethods::lookup_metamethod(value, "__unm") {
        return invoke(metamethod, &[value]);
    }
    Err(unary_error(UnaryOp::Neg, value))
}

pub(super) fn bit_not(
    value: Value,
    context: &mut OperatorContext<'_>,
) -> Result<Value, OperatorError> {
    if value.is_int() {
        let Some(value) = value.to_i64() else {
            return Err(unary_error(UnaryOp::BitNot, value));
        };
        return integer(context, !value);
    }
    Err(unary_error(UnaryOp::BitNot, value))
}
