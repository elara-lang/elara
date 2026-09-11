mod arithmetic;
mod compare;

use core::fmt;
use core::mem::size_of;
use core::ptr::NonNull;

use crate::ast::{BinaryOp, UnaryOp};
use crate::gc::GcAllocator;
use crate::status::ElaraStatus;
use crate::types::value_type_name;

use super::{
    ArrayError, GcHeader, InternPool, ObjBoxedI64, ObjString, ObjType, TableError, Value,
    array_len, table_len, val_from_i64,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperatorError {
    pub status: ElaraStatus,
    pub message: String,
}

impl OperatorError {
    pub(super) fn runtime(message: impl Into<String>) -> Self {
        Self {
            status: ElaraStatus::ErrRuntime,
            message: message.into(),
        }
    }

    pub(super) fn oom() -> Self {
        Self {
            status: ElaraStatus::ErrOom,
            message: "Out of memory".to_string(),
        }
    }
}

impl fmt::Display for OperatorError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for OperatorError {}

pub type OperatorInvoker<'a> = dyn FnMut(Value, &[Value]) -> Result<Value, OperatorError> + 'a;

pub struct OperatorContext<'a> {
    pub alloc: &'a mut GcAllocator,
    pub all_objects: &'a mut *mut GcHeader,
    pub pool: &'a mut InternPool,
    pub gc_color: u8,
}

impl<'a> OperatorContext<'a> {
    pub fn new(
        alloc: &'a mut GcAllocator,
        all_objects: &'a mut *mut GcHeader,
        pool: &'a mut InternPool,
        gc_color: u8,
    ) -> Self {
        Self {
            alloc,
            all_objects,
            pool,
            gc_color,
        }
    }
}

fn allocate_boxed(context: &mut OperatorContext<'_>, value: i64) -> Option<NonNull<GcHeader>> {
    let raw = context.alloc.alloc_bytes(size_of::<ObjBoxedI64>())?;
    let pointer = raw.as_ptr().cast::<ObjBoxedI64>();
    // SAFETY: `raw` is an aligned allocation of `size_of::<ObjBoxedI64>()`
    // bytes; linking it prepends a freshly initialized object to `all_objects`.
    unsafe {
        pointer.write(ObjBoxedI64::new(value, context.gc_color));
        (*pointer).header.next = *context.all_objects;
        *context.all_objects = pointer.cast::<GcHeader>();
        Some(NonNull::new_unchecked(pointer.cast::<GcHeader>()))
    }
}

pub(super) fn integer(
    context: &mut OperatorContext<'_>,
    value: i64,
) -> Result<Value, OperatorError> {
    val_from_i64(value, || allocate_boxed(context, value)).ok_or_else(OperatorError::oom)
}

pub(super) fn string(
    context: &mut OperatorContext<'_>,
    bytes: &[u8],
) -> Result<Value, OperatorError> {
    let alloc = &mut *context.alloc;
    let all_objects = &mut *context.all_objects;
    let pool = &mut *context.pool;
    let Some(string) = pool.new_string(alloc, all_objects, context.gc_color, bytes) else {
        return Err(OperatorError::oom());
    };
    Ok(Value::from_obj(string.cast::<GcHeader>(), ObjType::String))
}

pub(super) fn map_array_error(error: ArrayError) -> OperatorError {
    OperatorError {
        status: error.status,
        message: error.message,
    }
}

pub(super) fn map_table_error(error: TableError) -> OperatorError {
    OperatorError {
        status: error.status,
        message: error.message,
    }
}

fn binary_symbol(op: BinaryOp) -> &'static str {
    match op {
        BinaryOp::Add => "+",
        BinaryOp::Sub => "-",
        BinaryOp::Mul => "*",
        BinaryOp::Div => "/",
        BinaryOp::Mod => "%",
        BinaryOp::Pow => "**",
        BinaryOp::BitAnd => "&",
        BinaryOp::BitOr => "|",
        BinaryOp::BitXor => "^",
        BinaryOp::Shl => "<<",
        BinaryOp::Shr => ">>",
        BinaryOp::In => "in",
        BinaryOp::Eq => "==",
        BinaryOp::Ne => "!=",
        BinaryOp::Lt => "<",
        BinaryOp::Le => "<=",
        BinaryOp::Gt => ">",
        BinaryOp::Ge => ">=",
        BinaryOp::And => "and",
        BinaryOp::Or => "or",
        BinaryOp::NullCoalesce => "??",
    }
}

fn unary_symbol(op: UnaryOp) -> &'static str {
    match op {
        UnaryOp::Neg => "-",
        UnaryOp::Not => "not",
        UnaryOp::BitNot => "~",
        UnaryOp::Len => "#",
    }
}

pub(super) fn binary_error(op: BinaryOp, left: Value, right: Value) -> OperatorError {
    OperatorError::runtime(format!(
        "Attempt to perform '{}' on {} and {}",
        binary_symbol(op),
        value_type_name(left),
        value_type_name(right)
    ))
}

pub(super) fn unary_error(op: UnaryOp, value: Value) -> OperatorError {
    OperatorError::runtime(format!(
        "Attempt to perform '{}' on {}",
        unary_symbol(op),
        value_type_name(value)
    ))
}

pub(super) fn compare_error(left: Value, right: Value) -> OperatorError {
    OperatorError::runtime(format!(
        "Attempt to compare {} and {}",
        value_type_name(left),
        value_type_name(right)
    ))
}

pub(super) fn in_error(left: Value, right: Value) -> OperatorError {
    OperatorError::runtime(format!(
        "Attempt to use 'in' with {} and {}",
        value_type_name(left),
        value_type_name(right)
    ))
}

fn length(value: Value, invoke: &mut OperatorInvoker<'_>) -> Result<Value, OperatorError> {
    if value.is_obj_type(ObjType::String) {
        // SAFETY: The value tag was verified as ObjType::String.
        let bytes = unsafe { (*value.as_obj().cast::<ObjString>()).as_bytes() };
        return Ok(Value::from_i48(bytes.len() as i64));
    }
    if value.is_obj_type(ObjType::Array) {
        return array_len(value).map_err(map_array_error);
    }
    if value.is_obj_type(ObjType::Table) {
        if let Some(metamethod) = super::table::metamethod(value, "__len") {
            let result = invoke(metamethod, &[value])?;
            if !result.is_int() {
                return Err(OperatorError::runtime("__len must return an int"));
            }
            return Ok(result);
        }
        return table_len(value).map_err(map_table_error);
    }
    Err(OperatorError::runtime(format!(
        "Attempt to get length of {}",
        value_type_name(value)
    )))
}

#[must_use]
pub fn ternary_operator(condition: Value, then_value: Value, else_value: Value) -> Value {
    if condition.is_truthy() {
        then_value
    } else {
        else_value
    }
}

pub fn binary_operator(
    op: BinaryOp,
    left: Value,
    right: Value,
    context: &mut OperatorContext<'_>,
    invoke: &mut OperatorInvoker<'_>,
) -> Result<Value, OperatorError> {
    match op {
        BinaryOp::And => Ok(if left.is_truthy() { right } else { left }),
        BinaryOp::Or => Ok(if left.is_truthy() { left } else { right }),
        BinaryOp::NullCoalesce => Ok(if left.is_nil() { right } else { left }),
        BinaryOp::Add
        | BinaryOp::Sub
        | BinaryOp::Mul
        | BinaryOp::Div
        | BinaryOp::Mod
        | BinaryOp::Pow
        | BinaryOp::BitAnd
        | BinaryOp::BitOr
        | BinaryOp::BitXor
        | BinaryOp::Shl
        | BinaryOp::Shr => arithmetic::binary(op, left, right, context, invoke),
        BinaryOp::Eq
        | BinaryOp::Ne
        | BinaryOp::Lt
        | BinaryOp::Le
        | BinaryOp::Gt
        | BinaryOp::Ge
        | BinaryOp::In => compare::binary(op, left, right, invoke),
    }
}

pub fn unary_operator(
    op: UnaryOp,
    value: Value,
    context: &mut OperatorContext<'_>,
    invoke: &mut OperatorInvoker<'_>,
) -> Result<Value, OperatorError> {
    match op {
        UnaryOp::Not => Ok(Value::from_bool(value.is_falsy())),
        UnaryOp::Neg => arithmetic::neg(value, context, invoke),
        UnaryOp::BitNot => arithmetic::bit_not(value, context),
        UnaryOp::Len => length(value, invoke),
    }
}
