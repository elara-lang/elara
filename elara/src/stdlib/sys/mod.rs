use core::fmt;
use core::mem::size_of;
use core::ptr::NonNull;
use std::time::Instant;

use crate::gc::GcAllocator;
use crate::status::ElaraStatus;
use crate::value::{
    GcHeader, InternPool, ObjBoxedI64, ObjType, TableError as ValueTableError, Value,
    table_from_entries, val_from_i64,
};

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

    fn check_arity(function: &str, args: &[Value]) -> Result<(), SysError> {
        if args.is_empty() {
            return Ok(());
        }
        Err(SysError::runtime(format!(
            "sys.{function} expects 0 arguments"
        )))
    }

    pub fn clock_ns(
        &self,
        context: &mut SysContext<'_>,
        args: &[Value],
    ) -> Result<Value, SysError> {
        Self::check_arity("clock_ns", args)?;
        let elapsed = context.started.elapsed().as_nanos() as i64;
        context.int_value(elapsed)
    }

    pub fn mem_used(
        &self,
        context: &mut SysContext<'_>,
        args: &[Value],
    ) -> Result<Value, SysError> {
        Self::check_arity("mem_used", args)?;
        let used = context.alloc.bytes_allocated as i64;
        context.int_value(used)
    }

    pub fn gas_remaining(
        &self,
        context: &mut SysContext<'_>,
        args: &[Value],
    ) -> Result<Value, SysError> {
        Self::check_arity("gas_remaining", args)?;
        let remaining = if context.gas_limit == 0 {
            -1
        } else {
            context.gas_remaining
        };
        context.int_value(remaining)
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
