use core::fmt;

use crate::status::ElaraStatus;
use crate::types::value_type_name;
use crate::value::{ObjArray, ObjTable, ObjType, TABLE_FLAG_FROZEN, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceError {
    pub status: ElaraStatus,
    pub message: String,
}

impl PlaceError {
    fn runtime(message: impl Into<String>) -> Self {
        Self {
            status: ElaraStatus::ErrRuntime,
            message: message.into(),
        }
    }
}

impl fmt::Display for PlaceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for PlaceError {}

pub fn check_table_write_target(target: Value) -> Result<(), PlaceError> {
    if !target.is_obj_type(ObjType::Table) {
        return Ok(());
    }
    // SAFETY: The value tag was verified as ObjType::Table, so it points to a
    // live ObjTable with initialized flags.
    let table = unsafe { &*target.as_obj().cast::<ObjTable>() };
    if table.flags & TABLE_FLAG_FROZEN != 0 {
        return Err(PlaceError::runtime("Cannot modify frozen table"));
    }
    Ok(())
}

pub fn check_array_write_index(target: Value, index: Value) -> Result<Option<i64>, PlaceError> {
    if !target.is_obj_type(ObjType::Array) {
        return Ok(None);
    }
    if !index.is_int() {
        return Err(PlaceError::runtime(format!(
            "Array index must be an int, got {}",
            value_type_name(index)
        )));
    }
    let Some(index) = index.to_i64() else {
        return Err(PlaceError::runtime("Array index must be an int, got int"));
    };
    // SAFETY: The value tag was verified as ObjType::Array, so it points to a
    // live ObjArray with an initialized length.
    let array = unsafe { &*target.as_obj().cast::<ObjArray>() };
    let len = i64::from(array.len);
    let normalized = if index < 0 { len + index } else { index };
    if normalized < 0 || normalized > len {
        return Err(PlaceError::runtime("Array index out of bounds"));
    }
    Ok(Some(normalized))
}
