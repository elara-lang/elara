use core::fmt;

use crate::status::ElaraStatus;

use super::{ObjEnum, ObjStruct, ObjType, Value, table};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetamethodError {
    pub status: ElaraStatus,
    pub message: String,
}

impl MetamethodError {
    fn runtime(message: impl Into<String>) -> Self {
        Self {
            status: ElaraStatus::ErrRuntime,
            message: message.into(),
        }
    }
}

impl fmt::Display for MetamethodError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for MetamethodError {}

pub type MetamethodInvoker<'a> = dyn FnMut(Value, &[Value]) -> Result<Value, MetamethodError> + 'a;

fn struct_method(value: Value, name: &str) -> Option<Value> {
    // SAFETY: The value tag was verified as ObjType::Struct.
    let instance = unsafe { &*value.as_obj().cast::<ObjStruct>() };
    if instance.ty.is_null() {
        return None;
    }
    // SAFETY: A non-null descriptor is a live ObjStructType.
    let methods = unsafe { (*instance.ty).methods };
    table::named_field(methods, name)
}

fn enum_method(value: Value, name: &str) -> Option<Value> {
    // SAFETY: The value tag was verified as ObjType::Enum.
    let instance = unsafe { &*value.as_obj().cast::<ObjEnum>() };
    if instance.ty.is_null() {
        return None;
    }
    // SAFETY: A non-null descriptor is a live ObjEnumType.
    let methods = unsafe { (*instance.ty).methods };
    table::named_field(methods, name)
}

fn method_lookup(value: Value, name: &str) -> Option<Value> {
    if value.is_obj_type(ObjType::Struct) {
        struct_method(value, name)
    } else if value.is_obj_type(ObjType::Enum) {
        enum_method(value, name)
    } else {
        None
    }
}

pub fn lookup_metamethod(value: Value, name: &str) -> Option<Value> {
    if value.is_obj_type(ObjType::Table) {
        return table::metamethod(value, name);
    }
    method_lookup(value, name)
}

pub fn binary_metamethod(left: Value, right: Value, name: &str) -> Option<(Value, [Value; 2])> {
    if let Some(metamethod) =
        table::metamethod(left, name).or_else(|| table::metamethod(right, name))
    {
        return Some((metamethod, [left, right]));
    }
    if let Some(metamethod) = method_lookup(left, name) {
        return Some((metamethod, [left, right]));
    }
    method_lookup(right, name).map(|metamethod| (metamethod, [right, left]))
}

pub fn tostring_metamethod(
    value: Value,
    invoke: &mut MetamethodInvoker<'_>,
) -> Result<Option<Value>, MetamethodError> {
    let Some(metamethod) = lookup_metamethod(value, "__tostring") else {
        return Ok(None);
    };
    let result = invoke(metamethod, &[value])?;
    if !result.is_obj_type(ObjType::String) {
        return Err(MetamethodError::runtime("__tostring must return a string"));
    }
    Ok(Some(result))
}

fn is_function_value(value: Value) -> bool {
    value.is_obj_type(ObjType::Closure) || value.is_obj_type(ObjType::NativeFn)
}

fn is_callable_value(value: Value) -> bool {
    if is_function_value(value) {
        return true;
    }
    value.is_obj_type(ObjType::Table)
        && table::metamethod(value, "__call").is_some_and(is_function_value)
}

pub fn close_value(
    value: Value,
    err: Value,
    invoke: &mut MetamethodInvoker<'_>,
) -> Result<(), MetamethodError> {
    if value.is_nil() || (value.is_bool() && !value.as_bool()) {
        return Ok(());
    }
    let Some(metamethod) = lookup_metamethod(value, "__close") else {
        return Err(MetamethodError::runtime(
            "Variable marked with 'defer' has no '__close' metamethod",
        ));
    };
    if !is_callable_value(metamethod) {
        return Err(MetamethodError::runtime(
            "Variable marked with 'defer' has no '__close' metamethod",
        ));
    }
    let _ = invoke(metamethod, &[value, err])?;
    Ok(())
}
