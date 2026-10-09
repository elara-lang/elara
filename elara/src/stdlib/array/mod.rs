use core::fmt;

use crate::gc::GcAllocator;
use crate::status::ElaraStatus;
use crate::types::value_type_name;
use crate::value::{ARRAY_FLAG_FROZEN, GcHeader, InternPool, ObjArray, ObjType, Value};
use crate::vm::RaisedError;

mod method;
mod query;
mod structural;

pub type ArrayInvoker<'a> = dyn FnMut(Value, &[Value]) -> Result<Value, RaisedError> + 'a;

pub(super) fn ensure_mutable(pointer: *mut ObjArray) -> Result<(), ArrayError> {
    // SAFETY: Callers pass a live ObjArray.
    if unsafe { (*pointer).reserved & ARRAY_FLAG_FROZEN != 0 } {
        return Err(ArrayError::runtime("Cannot modify frozen table"));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArrayError {
    pub status: ElaraStatus,
    pub message: String,
}

impl ArrayError {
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

    pub(super) fn from_value_error(error: crate::value::ArrayError) -> Self {
        Self {
            status: error.status,
            message: error.message,
        }
    }

    pub(super) fn from_raised(error: RaisedError) -> Self {
        Self {
            status: error.status,
            message: error.message,
        }
    }
}

impl fmt::Display for ArrayError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ArrayError {}

pub struct ArrayContext<'a> {
    pub alloc: &'a mut GcAllocator,
    pub all_objects: &'a mut *mut GcHeader,
    pub pool: &'a mut InternPool,
    pub gc_color: u8,
}

impl<'a> ArrayContext<'a> {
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

    pub(super) fn new_array(&mut self, values: &[Value]) -> Result<Value, ArrayError> {
        let alloc = &mut *self.alloc;
        let all_objects = &mut *self.all_objects;
        let Some(array) = ObjArray::from_values(alloc, all_objects, self.gc_color, values) else {
            return Err(ArrayError::oom());
        };
        Ok(Value::from_obj(array.cast::<GcHeader>(), ObjType::Array))
    }

    pub(super) fn new_array_with_capacity(&mut self, capacity: usize) -> Result<Value, ArrayError> {
        let alloc = &mut *self.alloc;
        let all_objects = &mut *self.all_objects;
        let Some(array) = ObjArray::new(alloc, all_objects, self.gc_color, capacity) else {
            return Err(ArrayError::oom());
        };
        Ok(Value::from_obj(array.cast::<GcHeader>(), ObjType::Array))
    }

    pub(super) fn new_string(&mut self, bytes: &[u8]) -> Result<Value, ArrayError> {
        let alloc = &mut *self.alloc;
        let all_objects = &mut *self.all_objects;
        let Some(string) = self
            .pool
            .new_string(alloc, all_objects, self.gc_color, bytes)
        else {
            return Err(ArrayError::oom());
        };
        Ok(Value::from_obj(string.cast::<GcHeader>(), ObjType::String))
    }
}

#[derive(Debug, Default)]
pub struct ArrayModule;

impl ArrayModule {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    pub(super) fn check_arity(
        function: &str,
        args: &[Value],
        expected: usize,
    ) -> Result<(), ArrayError> {
        if args.len() == expected {
            return Ok(());
        }
        let argument = if expected == 1 {
            "argument"
        } else {
            "arguments"
        };
        Err(ArrayError::runtime(format!(
            "array.{function} expects {expected} {argument}"
        )))
    }

    pub(super) fn check_arity_range(
        function: &str,
        args: &[Value],
        min: usize,
        max: usize,
    ) -> Result<(), ArrayError> {
        if min == max {
            return Self::check_arity(function, args, min);
        }
        if args.len() >= min && args.len() <= max {
            return Ok(());
        }
        Err(ArrayError::runtime(format!(
            "array.{function} expects {min} or {max} arguments"
        )))
    }

    pub(super) fn array_argument(function: &str, value: Value) -> Result<Value, ArrayError> {
        if value.is_obj_type(ObjType::Array) {
            Ok(value)
        } else {
            Err(ArrayError::runtime(format!(
                "array.{function} expects an array"
            )))
        }
    }

    pub(super) fn index_argument(value: Value) -> Result<i64, ArrayError> {
        if value.is_int() {
            Ok(value.to_i64().unwrap_or(0))
        } else {
            Err(ArrayError::runtime(format!(
                "Array index must be an int, got {}",
                value_type_name(value)
            )))
        }
    }
}
