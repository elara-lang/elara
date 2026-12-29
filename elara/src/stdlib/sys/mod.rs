use core::fmt;
use core::mem::size_of;
use core::ptr::NonNull;
use std::time::Instant;

use crate::gc::GcAllocator;
use crate::status::ElaraStatus;
use crate::value::{
    GcHeader, InternPool, ObjArray, ObjBoxedI64, ObjString, ObjType, TableError as ValueTableError,
    Value, array_freeze, table_from_entries, val_from_i64,
};
use crate::vm::ELARA_CAP_SYS_ENV;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SysError {
    pub status: ElaraStatus,
    pub message: String,
}

impl SysError {
    fn runtime(message: impl Into<String>) -> Self {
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

    fn from_table_error(error: ValueTableError) -> Self {
        Self {
            status: error.status,
            message: error.message,
        }
    }

    fn from_array_error(error: crate::value::ArrayError) -> Self {
        Self {
            status: error.status,
            message: error.message,
        }
    }
}

impl fmt::Display for SysError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for SysError {}

pub struct SysContext<'a> {
    pub alloc: &'a mut GcAllocator,
    pub all_objects: &'a mut *mut GcHeader,
    pub pool: &'a mut InternPool,
    pub gc_color: u8,
    pub started: Instant,
    pub gas_remaining: i64,
    pub gas_limit: i64,
    pub capabilities: u32,
    pub sys_args: Vec<String>,
}

impl<'a> SysContext<'a> {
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
            started: Instant::now(),
            gas_remaining: 0,
            gas_limit: 0,
            capabilities: 0,
            sys_args: Vec::new(),
        }
    }

    fn new_string(&mut self, bytes: &[u8]) -> Result<Value, SysError> {
        let alloc = &mut *self.alloc;
        let all_objects = &mut *self.all_objects;
        let Some(string) = self
            .pool
            .new_string(alloc, all_objects, self.gc_color, bytes)
        else {
            return Err(SysError::oom());
        };
        Ok(Value::from_obj(string.cast::<GcHeader>(), ObjType::String))
    }

    fn int_value(&mut self, value: i64) -> Result<Value, SysError> {
        let alloc = &mut *self.alloc;
        let all_objects = &mut *self.all_objects;
        let gc_color = self.gc_color;
        val_from_i64(value, || {
            allocate_boxed_i64(alloc, all_objects, gc_color, value)
        })
        .ok_or_else(SysError::oom)
    }

    fn new_array(&mut self, values: &[Value]) -> Result<Value, SysError> {
        let alloc = &mut *self.alloc;
        let all_objects = &mut *self.all_objects;
        let Some(array) = ObjArray::from_values(alloc, all_objects, self.gc_color, values) else {
            return Err(SysError::oom());
        };
        Ok(Value::from_obj(array.cast::<GcHeader>(), ObjType::Array))
    }
}

fn allocate_boxed_i64(
    alloc: &mut GcAllocator,
    all_objects: &mut *mut GcHeader,
    gc_color: u8,
    value: i64,
) -> Option<NonNull<GcHeader>> {
    let raw = alloc.alloc_bytes(size_of::<ObjBoxedI64>())?;
    let pointer = raw.as_ptr().cast::<ObjBoxedI64>();
    // SAFETY: `raw` is an aligned allocation of `size_of::<ObjBoxedI64>()`
    // bytes; linking it prepends a freshly initialized object to `all_objects`.
    unsafe {
        pointer.write(ObjBoxedI64::new(value, gc_color));
        (*pointer).header.next = *all_objects;
        *all_objects = pointer.cast::<GcHeader>();
        Some(NonNull::new_unchecked(pointer.cast::<GcHeader>()))
    }
}

#[derive(Debug, Default)]
pub struct SysModule;

impl SysModule {
    pub const VERSION: &'static str = "Elara 1.0.0";

    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    fn check_arity(function: &str, args: &[Value], expected: usize) -> Result<(), SysError> {
        if args.len() == expected {
            return Ok(());
        }
        let argument = if expected == 1 {
            "argument"
        } else {
            "arguments"
        };
        Err(SysError::runtime(format!(
            "sys.{function} expects {expected} {argument}"
        )))
    }

    fn require_sys_env(context: &SysContext<'_>, function: &str) -> Result<(), SysError> {
        if context.capabilities & ELARA_CAP_SYS_ENV == 0 {
            return Err(SysError::runtime(format!(
                "sys.{function} requires ELARA_CAP_SYS_ENV"
            )));
        }
        Ok(())
    }

    pub fn clock_ns(
        &self,
        context: &mut SysContext<'_>,
        args: &[Value],
    ) -> Result<Value, SysError> {
        Self::check_arity("clock_ns", args, 0)?;
        let elapsed = context.started.elapsed().as_nanos() as i64;
        context.int_value(elapsed)
    }

    pub fn mem_used(
        &self,
        context: &mut SysContext<'_>,
        args: &[Value],
    ) -> Result<Value, SysError> {
        Self::check_arity("mem_used", args, 0)?;
        let used = context.alloc.bytes_allocated as i64;
        context.int_value(used)
    }

    pub fn gas_remaining(
        &self,
        context: &mut SysContext<'_>,
        args: &[Value],
    ) -> Result<Value, SysError> {
        Self::check_arity("gas_remaining", args, 0)?;
        let remaining = if context.gas_limit == 0 {
            -1
        } else {
            context.gas_remaining
        };
        context.int_value(remaining)
    }

    pub fn env(&self, context: &mut SysContext<'_>, args: &[Value]) -> Result<Value, SysError> {
        Self::require_sys_env(context, "env")?;
        Self::check_arity("env", args, 1)?;
        let name = args[0];
        if !name.is_obj_type(ObjType::String) {
            return Err(SysError::runtime("sys.env expects a string"));
        }
        // SAFETY: The value tag was verified as ObjType::String.
        let bytes = unsafe { (*name.as_obj().cast::<ObjString>()).as_bytes() };
        if bytes.is_empty() {
            return Ok(Value::NIL);
        }
        let Ok(name) = std::str::from_utf8(bytes) else {
            return Ok(Value::NIL);
        };
        if name.contains('=') || name.contains('\0') {
            return Ok(Value::NIL);
        }
        let Some(value) = std::env::var_os(name) else {
            return Ok(Value::NIL);
        };
        let Some(value) = value.into_string().ok() else {
            return Ok(Value::NIL);
        };
        context.new_string(value.as_bytes())
    }

    pub fn args(&self, context: &mut SysContext<'_>) -> Result<Value, SysError> {
        Self::require_sys_env(context, "args")?;
        let raw = context.sys_args.clone();
        let mut values = Vec::with_capacity(raw.len());
        for item in &raw {
            values.push(context.new_string(item.as_bytes())?);
        }
        let array = context.new_array(&values)?;
        array_freeze(array).map_err(SysError::from_array_error)
    }

    pub fn version(&self, context: &mut SysContext<'_>) -> Result<Value, SysError> {
        context.new_string(Self::VERSION.as_bytes())
    }

    pub fn exports(&self, context: &mut SysContext<'_>) -> Result<Value, SysError> {
        let version = self.version(context)?;
        let key = context.new_string(b"version")?;
        table_from_entries(
            &[(key, version)],
            &mut *context.alloc,
            &mut *context.all_objects,
            context.gc_color,
        )
        .map_err(SysError::from_table_error)
    }
}
