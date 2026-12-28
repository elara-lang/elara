use core::fmt;

use crate::status::ElaraStatus;
use crate::value::{ObjTable, ObjType, TABLE_FLAG_FROZEN, Value, array_write_index};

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
    array_write_index(target, index)
        .map(Some)
        .map_err(|error| PlaceError {
            status: error.status,
            message: error.message,
        })
}
