use core::fmt;

use crate::status::ElaraStatus;

use super::nan::{ObjType, Value};
use super::objects::{ObjEnum, ObjStruct};
use super::string::ObjString;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableKeyError {
    pub status: ElaraStatus,
    pub message: String,
}

impl fmt::Display for TableKeyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for TableKeyError {}

impl TableKeyError {
    fn runtime(message: String) -> Self {
        Self {
            status: ElaraStatus::ErrRuntime,
            message,
        }
    }
}

pub fn validate_table_key(value: Value) -> Result<(), TableKeyError> {
    if value.is_nil() || (value.is_float() && value.as_f64().is_nan()) {
        return Err(TableKeyError::runtime(
            "Invalid table key: nil or NaN".to_string(),
        ));
    }

    if value.is_obj_type(ObjType::Struct) {
        let name = struct_type_name(value);
        return Err(TableKeyError::runtime(format!(
            "Invalid table key: {}",
            type_label(name, "struct")
        )));
    }

    if value.is_obj_type(ObjType::Enum) {
        let name = enum_type_name(value);
        return Err(TableKeyError::runtime(format!(
            "Invalid table key: {}",
            type_label(name, "enum")
        )));
    }

    if value.is_obj_type(ObjType::Tuple) {
        return Err(TableKeyError::runtime(
            "Invalid table key: tuple".to_string(),
        ));
    }

    Ok(())
}

fn struct_type_name(value: Value) -> *mut ObjString {
    // SAFETY: The value is tagged ObjType::Struct.
    unsafe {
        let object = value.as_obj().cast::<ObjStruct>();
        let ty = (*object).ty;
        if ty.is_null() {
            core::ptr::null_mut()
        } else {
            (*ty).name
        }
    }
}

fn enum_type_name(value: Value) -> *mut ObjString {
    // SAFETY: The value is tagged ObjType::Enum.
    unsafe {
        let object = value.as_obj().cast::<ObjEnum>();
        let ty = (*object).ty;
        if ty.is_null() {
            core::ptr::null_mut()
        } else {
            (*ty).name
        }
    }
}

fn type_label(name: *mut ObjString, fallback: &str) -> String {
    if name.is_null() {
        return fallback.to_string();
    }
    // SAFETY: A non-null type name points to a live ObjString.
    let bytes = unsafe { (*name).as_bytes() };
    String::from_utf8_lossy(bytes).into_owned()
}
