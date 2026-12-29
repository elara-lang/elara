use core::ptr::NonNull;

use crate::gc::{GC_FIXED, GcAllocator};
use crate::value::{GcHeader, InternPool, ObjString, ObjType, Value};

use super::error::RaisedError;

pub struct ErrorIntrinsics {
    assertion_failed: *mut ObjString,
    panic_arity_message: *mut ObjString,
    assert_arity_message: *mut ObjString,
}

impl ErrorIntrinsics {
    pub fn new(
        alloc: &mut GcAllocator,
        all_objects: &mut *mut GcHeader,
        pool: &mut InternPool,
    ) -> Option<Self> {
        let assertion_failed =
            pool.intern_always(alloc, all_objects, GC_FIXED, b"Assertion failed")?;
        let panic_arity_message =
            pool.intern_always(alloc, all_objects, GC_FIXED, b"panic expects 1 argument")?;
        let assert_arity_message = pool.intern_always(
            alloc,
            all_objects,
            GC_FIXED,
            b"assert expects 1 or 2 arguments",
        )?;
        Some(Self {
            assertion_failed: assertion_failed.as_ptr(),
            panic_arity_message: panic_arity_message.as_ptr(),
            assert_arity_message: assert_arity_message.as_ptr(),
        })
    }

    pub fn panic(&self, args: &[Value]) -> Result<Value, RaisedError> {
        match args {
            [payload] => Err(RaisedError::payload(*payload)),
            _ => Err(RaisedError::runtime(
                "panic expects 1 argument",
                self.string_value(self.panic_arity_message),
            )),
        }
    }

    pub fn assert(&self, args: &[Value]) -> Result<Value, RaisedError> {
        match args {
            [condition] => self.assert_condition(*condition, self.assertion_failed_value()),
            [condition, message] => self.assert_condition(*condition, *message),
            _ => Err(RaisedError::runtime(
                "assert expects 1 or 2 arguments",
                self.string_value(self.assert_arity_message),
            )),
        }
    }

    fn assert_condition(&self, condition: Value, message: Value) -> Result<Value, RaisedError> {
        if condition.is_truthy() {
            Ok(condition)
        } else {
            Err(RaisedError::payload(message))
        }
    }

    #[must_use]
    pub fn assertion_failed_value(&self) -> Value {
        self.string_value(self.assertion_failed)
    }

    fn string_value(&self, pointer: *mut ObjString) -> Value {
        let Some(header) = NonNull::new(pointer.cast::<GcHeader>()) else {
            return Value::NIL;
        };
        Value::from_obj(header, ObjType::String)
    }
}
