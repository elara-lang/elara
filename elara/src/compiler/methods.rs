use core::fmt;

use crate::status::ElaraStatus;
use crate::types::runtime::value_type_name;
use crate::value::{ObjEnum, ObjString, ObjStruct, ObjTable, ObjType, Value};

use super::callable::is_callable_value;

pub const ARRAY_METHODS: &[&str] = &[
    "push", "pop", "insert", "remove", "slice", "contains", "join", "reverse", "sort", "copy",
    "clear", "concat",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MethodError {
    pub status: ElaraStatus,
    pub message: String,
}

impl MethodError {
    fn runtime(message: impl Into<String>) -> Self {
        Self {
            status: ElaraStatus::ErrRuntime,
            message: message.into(),
        }
    }
}

impl fmt::Display for MethodError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for MethodError {}

#[derive(Debug, Clone, PartialEq)]
pub enum ResolvedMethod {
    Callable { callable: Value, receiver: Value },
    ArrayIntrinsic { name: String },
}

pub fn resolve_method(receiver: Value, method: &str) -> Result<ResolvedMethod, MethodError> {
    if receiver.is_obj_type(ObjType::Struct) {
        // SAFETY: The receiver is tagged as ObjType::Struct.
        let instance = unsafe { &*receiver.as_obj().cast::<ObjStruct>() };
        let methods = if instance.ty.is_null() {
            core::ptr::null_mut()
        } else {
            // SAFETY: A non-null struct descriptor is a live ObjStructType.
            unsafe { (*instance.ty).methods }
        };
        if let Some(callable) = lookup_table_field(methods, method) {
            return Ok(ResolvedMethod::Callable { callable, receiver });
        }
        return Err(MethodError::runtime(format!(
            "Unknown method '{}' on type '{}'",
            method,
            value_type_name(receiver)
        )));
    }
    if receiver.is_obj_type(ObjType::Enum) {
        // SAFETY: The receiver is tagged as ObjType::Enum.
        let instance = unsafe { &*receiver.as_obj().cast::<ObjEnum>() };
        let methods = if instance.ty.is_null() {
            core::ptr::null_mut()
        } else {
            // SAFETY: A non-null enum descriptor is a live ObjEnumType.
            unsafe { (*instance.ty).methods }
        };
        if let Some(callable) = lookup_table_field(methods, method) {
            return Ok(ResolvedMethod::Callable { callable, receiver });
        }
        return Err(MethodError::runtime(format!(
            "Unknown method '{}' on type '{}'",
            method,
            value_type_name(receiver)
        )));
    }
    if receiver.is_obj_type(ObjType::Table) {
        let table = receiver.as_obj().cast::<ObjTable>();
        let value = lookup_table_field(table, method).unwrap_or(Value::NIL);
        if !is_callable_value(value) {
            return Err(MethodError::runtime(format!(
                "Attempt to call a non-function value ({})",
                value_type_name(value)
            )));
        }
        return Ok(ResolvedMethod::Callable {
            callable: value,
            receiver,
        });
    }
    if receiver.is_obj_type(ObjType::Array) {
        if ARRAY_METHODS.contains(&method) {
            return Ok(ResolvedMethod::ArrayIntrinsic {
                name: method.to_string(),
            });
        }
        return Err(MethodError::runtime(format!(
            "Attempt to call method '{}' on array",
            method
        )));
    }
    Err(MethodError::runtime(format!(
        "Attempt to call method '{}' on {}",
        method,
        value_type_name(receiver)
    )))
}

fn lookup_table_field(table: *mut ObjTable, name: &str) -> Option<Value> {
    if table.is_null() {
        return None;
    }
    // SAFETY: A non-null table pointer references a live ObjTable.
    let (entries, mask) = unsafe {
        let table = &*table;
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
