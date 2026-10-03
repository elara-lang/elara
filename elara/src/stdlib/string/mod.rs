use core::fmt;

use crate::gc::GcAllocator;
use crate::status::ElaraStatus;
use crate::types::value_type_name;
use crate::value::{GcHeader, InternPool, ObjArray, ObjString, ObjType, Value};

mod build;
mod bytes;
mod search;
mod transform;
mod utf8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StringError {
    pub status: ElaraStatus,
    pub message: String,
}

impl StringError {
    pub(super) fn runtime(message: impl Into<String>) -> Self {
        Self {
            status: ElaraStatus::ErrRuntime,
            message: message.into(),
        }
    }

    fn oom() -> Self {
        Self {
            status: ElaraStatus::ErrOom,
            message: "Out of memory".to_string(),
        }
    }
}

impl fmt::Display for StringError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for StringError {}

pub struct StringContext<'a> {
    pub alloc: &'a mut GcAllocator,
    pub all_objects: &'a mut *mut GcHeader,
    pub pool: &'a mut InternPool,
    pub gc_color: u8,
}

impl<'a> StringContext<'a> {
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

    pub(super) fn new_string(&mut self, bytes: &[u8]) -> Result<Value, StringError> {
        let alloc = &mut *self.alloc;
        let all_objects = &mut *self.all_objects;
        let Some(string) = self
            .pool
            .new_string(alloc, all_objects, self.gc_color, bytes)
        else {
            return Err(StringError::oom());
        };
        Ok(Value::from_obj(string.cast::<GcHeader>(), ObjType::String))
    }

    pub(super) fn new_array(&mut self, values: &[Value]) -> Result<Value, StringError> {
        let alloc = &mut *self.alloc;
        let all_objects = &mut *self.all_objects;
        let Some(array) = ObjArray::from_values(alloc, all_objects, self.gc_color, values) else {
            return Err(StringError::oom());
        };
        Ok(Value::from_obj(array.cast::<GcHeader>(), ObjType::Array))
    }
}

#[derive(Debug, Default)]
pub struct StringModule;

impl StringModule {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    pub(super) fn check_arity(
        function: &str,
        args: &[Value],
        expected: usize,
    ) -> Result<(), StringError> {
        if args.len() == expected {
            return Ok(());
        }
        let argument = if expected == 1 {
            "argument"
        } else {
            "arguments"
        };
        Err(StringError::runtime(format!(
            "string.{function} expects {expected} {argument}"
        )))
    }

    pub(super) fn check_arity_range(
        function: &str,
        args: &[Value],
        min: usize,
        max: usize,
    ) -> Result<(), StringError> {
        if min == max {
            return Self::check_arity(function, args, min);
        }
        if args.len() >= min && args.len() <= max {
            return Ok(());
        }
        Err(StringError::runtime(format!(
            "string.{function} expects {min} or {max} arguments"
        )))
    }

    pub(super) fn string_argument(function: &str, value: Value) -> Result<Value, StringError> {
        if value.is_obj_type(ObjType::String) {
            Ok(value)
        } else {
            Err(StringError::runtime(format!(
                "string.{function} expects a string"
            )))
        }
    }

    pub(super) fn string_bytes<'a>(value: Value) -> &'a [u8] {
        // SAFETY: Callers verify the value is an ObjType::String; the payload
        // is immutable for the lifetime of the string object.
        unsafe { (*value.as_obj().cast::<ObjString>()).as_bytes() }
    }

    pub(super) fn int_argument(function: &str, value: Value) -> Result<i64, StringError> {
        if value.is_int() {
            Ok(value.to_i64().unwrap_or(0))
        } else {
            Err(StringError::runtime(format!(
                "string.{function} expects an int"
            )))
        }
    }

    pub(super) fn index_error(value: Value) -> StringError {
        StringError::runtime(format!(
            "String index must be an int, got {}",
            value_type_name(value)
        ))
    }
}
