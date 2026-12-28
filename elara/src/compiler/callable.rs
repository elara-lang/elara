use core::fmt;

use crate::status::ElaraStatus;
use crate::types::runtime::value_type_name;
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
