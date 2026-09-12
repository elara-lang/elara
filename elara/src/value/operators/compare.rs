use crate::ast::BinaryOp;

use crate::value::{ObjString, ObjType, Value, array_contains, metamethods, table, table_contains};

use super::{
    OperatorError, OperatorInvoker, compare_error, in_error, map_array_error, map_table_error,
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

fn equality(
    left: Value,
    right: Value,
    invoke: &mut OperatorInvoker<'_>,
) -> Result<bool, OperatorError> {
    let left_table = left.is_obj_type(ObjType::Table);
    let right_table = right.is_obj_type(ObjType::Table);
    if left_table || right_table {
        if !(left_table && right_table) {
            return Ok(false);
        }
        if let Some(eq) =
            table::metamethod(left, "__eq").or_else(|| table::metamethod(right, "__eq"))
        {
            let result = invoke(eq, &[left, right])?;
            return Ok(result.is_truthy());
        }
        return Ok(left.val_equal(right));
    }
    if let Some((metamethod, args)) = metamethods::binary_metamethod(left, right, "__eq") {
        let result = invoke(metamethod, &args)?;
        return Ok(result.is_truthy());
    }
    Ok(left.val_equal(right))
}

fn order_metamethod(left: Value, right: Value, name: &str) -> Option<(Value, [Value; 2])> {
    metamethods::binary_metamethod(left, right, name)
}

fn native_order(left: Value, right: Value, inclusive: bool) -> Option<bool> {
    if left.is_number() && right.is_number() {
        if let (Some(left), Some(right)) = (left.to_i64(), right.to_i64()) {
            return Some(if inclusive {
                left <= right
            } else {
                left < right
            });
        }
        let left = number_f64(left)?;
        let right = number_f64(right)?;
        if left.is_nan() || right.is_nan() {
            return Some(false);
        }
        return Some(if inclusive {
            left <= right
        } else {
            left < right
        });
    }
    if left.is_obj_type(ObjType::String) && right.is_obj_type(ObjType::String) {
        // SAFETY: Both values are tagged ObjType::String and point to live
        // immutable ObjString objects.
        let ordering = unsafe {
            let left = (*left.as_obj().cast::<ObjString>()).as_bytes();
            let right = (*right.as_obj().cast::<ObjString>()).as_bytes();
            left.cmp(right)
        };
        return Some(if inclusive {
            ordering.is_le()
        } else {
            ordering.is_lt()
        });
    }
    if left.is_bool() && right.is_bool() {
        let left = left.as_bool() as u8;
        let right = right.as_bool() as u8;
        return Some(if inclusive {
            left <= right
        } else {
            left < right
        });
    }
    None
}

fn native_lt(left: Value, right: Value) -> Option<bool> {
    native_order(left, right, false)
}

fn native_le(left: Value, right: Value) -> Option<bool> {
    native_order(left, right, true)
}

fn compare_lt(
    left: Value,
    right: Value,
    error_left: Value,
    error_right: Value,
    invoke: &mut OperatorInvoker<'_>,
) -> Result<Value, OperatorError> {
    if let Some((metamethod, args)) = order_metamethod(left, right, "__lt") {
        let result = invoke(metamethod, &args)?;
        return Ok(Value::from_bool(result.is_truthy()));
    }
    let result = native_lt(left, right).ok_or_else(|| compare_error(error_left, error_right))?;
    Ok(Value::from_bool(result))
}

fn compare_le(
    left: Value,
    right: Value,
    error_left: Value,
    error_right: Value,
    invoke: &mut OperatorInvoker<'_>,
) -> Result<Value, OperatorError> {
    if let Some((metamethod, args)) = order_metamethod(left, right, "__le") {
        let result = invoke(metamethod, &args)?;
        return Ok(Value::from_bool(result.is_truthy()));
    }
    if let Some((metamethod, args)) = order_metamethod(right, left, "__lt") {
        let result = invoke(metamethod, &args)?;
        return Ok(Value::from_bool(!result.is_truthy()));
    }
    let result = native_le(left, right).ok_or_else(|| compare_error(error_left, error_right))?;
    Ok(Value::from_bool(result))
}

fn compare_order(
    op: BinaryOp,
    left: Value,
    right: Value,
    invoke: &mut OperatorInvoker<'_>,
) -> Result<Value, OperatorError> {
    match op {
        BinaryOp::Lt => compare_lt(left, right, left, right, invoke),
        BinaryOp::Le => compare_le(left, right, left, right, invoke),
        BinaryOp::Gt => compare_lt(right, left, left, right, invoke),
        BinaryOp::Ge => compare_le(right, left, left, right, invoke),
        _ => unreachable!(),
    }
}

fn membership(
    left: Value,
    right: Value,
    invoke: &mut OperatorInvoker<'_>,
) -> Result<Value, OperatorError> {
    if right.is_obj_type(ObjType::String) {
        if !left.is_obj_type(ObjType::String) {
            return Err(in_error(left, right));
        }
        // SAFETY: Both values are tagged ObjType::String and point to live
        // immutable ObjString objects.
        let found = unsafe {
            let needle = (*left.as_obj().cast::<ObjString>()).as_bytes();
            let haystack = (*right.as_obj().cast::<ObjString>()).as_bytes();
            needle.is_empty()
                || haystack
                    .windows(needle.len())
                    .any(|window| window == needle)
        };
        return Ok(Value::from_bool(found));
    }
    if right.is_obj_type(ObjType::Array) {
        return array_contains(right, left)
            .map(Value::from_bool)
            .map_err(map_array_error);
    }
    if right.is_obj_type(ObjType::Table) {
        return table_contains(right, left)
            .map(Value::from_bool)
            .map_err(map_table_error);
    }
    let _ = invoke;
    Err(in_error(left, right))
}

pub(super) fn binary(
    op: BinaryOp,
    left: Value,
    right: Value,
    invoke: &mut OperatorInvoker<'_>,
) -> Result<Value, OperatorError> {
    match op {
        BinaryOp::Eq => Ok(Value::from_bool(equality(left, right, invoke)?)),
        BinaryOp::Ne => Ok(Value::from_bool(!equality(left, right, invoke)?)),
        BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
            compare_order(op, left, right, invoke)
        }
        BinaryOp::In => membership(left, right, invoke),
        _ => unreachable!(),
    }
}
