use core::fmt;

use crate::ast::{FnParams, TypeExpr};
use crate::status::ElaraStatus;
use crate::types::decl::ModuleTypes;
use crate::types::runtime::{check_runtime_value, resolve_runtime_type, value_type_name};
use crate::value::{ObjString, ObjTable, ObjType, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallError {
    pub status: ElaraStatus,
    pub message: String,
}

impl CallError {
    fn runtime(message: impl Into<String>) -> Self {
        Self {
            status: ElaraStatus::ErrRuntime,
            message: message.into(),
        }
    }
}

impl fmt::Display for CallError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for CallError {}

pub type CallInvoker<'a> = dyn FnMut(Value, &[Value]) -> Result<Value, CallError> + 'a;

pub fn dispatch_call(
    callee: Value,
    args: &[Value],
    invoke: &mut CallInvoker<'_>,
) -> Result<Value, CallError> {
    if is_function_value(callee) {
        return invoke(callee, args);
    }
    if callee.is_obj_type(ObjType::Table) {
        if let Some(callable) = table_metamethod(callee, "__call") {
            if !is_function_value(callable) {
                return Err(CallError::runtime("__call must be a function"));
            }
            let mut forwarded = Vec::with_capacity(args.len() + 1);
            forwarded.push(callee);
            forwarded.extend_from_slice(args);
            return invoke(callable, &forwarded);
        }
    }
    Err(CallError::runtime(format!(
        "Attempt to call a non-function value ({})",
        value_type_name(callee)
    )))
}

pub fn check_arity(fixed_params: usize, variadic: bool, arg_count: usize) -> Result<(), CallError> {
    if variadic {
        if arg_count < fixed_params {
            return Err(CallError::runtime(format!(
                "Wrong number of arguments: expected at least {fixed_params}, got {arg_count}"
            )));
        }
        Ok(())
    } else if arg_count != fixed_params {
        Err(CallError::runtime(format!(
            "Wrong number of arguments: expected {fixed_params}, got {arg_count}"
        )))
    } else {
        Ok(())
    }
}

pub fn check_parameters(
    params: &FnParams,
    values: &[Value],
    types: &ModuleTypes,
) -> Result<(), CallError> {
    for (param, value) in params.params.iter().zip(values) {
        if let Some(annotation) = &param.ty {
            check_annotation(*value, annotation, types)?;
        }
    }
    Ok(())
}

pub fn check_call_arguments(
    params: &FnParams,
    values: &[Value],
    types: &ModuleTypes,
) -> Result<(), CallError> {
    check_arity(params.params.len(), params.variadic.is_some(), values.len())?;
    check_parameters(params, values, types)
}

pub fn check_return_value(
    annotation: Option<&TypeExpr>,
    value: Value,
    types: &ModuleTypes,
) -> Result<(), CallError> {
    if let Some(annotation) = annotation {
        check_annotation(value, annotation, types)?;
    }
    Ok(())
}

fn check_annotation(
    value: Value,
    annotation: &TypeExpr,
    types: &ModuleTypes,
) -> Result<(), CallError> {
    let expected = resolve_runtime_type(annotation, types).map_err(|error| CallError {
        status: error.status,
        message: error.message,
    })?;
    check_runtime_value(value, &expected).map_err(|error| CallError {
        status: error.status,
        message: error.message,
    })
}

#[must_use]
pub fn is_callable_value(value: Value) -> bool {
    if is_function_value(value) {
        return true;
    }
    if !value.is_obj_type(ObjType::Table) {
        return false;
    }
    table_metamethod(value, "__call").is_some_and(is_function_value)
}

fn is_function_value(value: Value) -> bool {
    value.is_obj_type(ObjType::Closure) || value.is_obj_type(ObjType::NativeFn)
}

fn table_metamethod(table: Value, name: &str) -> Option<Value> {
    // SAFETY: The caller verified that `table` is tagged as ObjType::Table.
    let metatable = unsafe { (*table.as_obj().cast::<ObjTable>()).metatable };
    if metatable.is_null() {
        return None;
    }
    // SAFETY: A non-null metatable pointer references a live ObjTable.
    let (entries, mask) = unsafe {
        let table = &*metatable;
        (table.entries, table.mask)
    };
    if entries.is_null() {
        return None;
    }
    let capacity = mask as usize + 1;
    for slot in 0..capacity {
        // SAFETY: `slot < capacity` and `entries` owns `capacity` MapEntry slots.
        let entry = unsafe { &*entries.add(slot) };
        if entry.key.is_nil() || !entry.key.is_obj_type(ObjType::String) {
            continue;
        }
        // SAFETY: The key was verified as ObjType::String.
        let bytes = unsafe { (*entry.key.as_obj().cast::<ObjString>()).as_bytes() };
        if bytes == name.as_bytes() {
            return Some(entry.value);
        }
    }
    None
}
