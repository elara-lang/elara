use core::fmt;
use core::mem::size_of;
use core::ptr::NonNull;

use crate::gc::GcAllocator;
use crate::status::ElaraStatus;
use crate::value::{GcHeader, InternPool, ObjBoxedI64, Value, val_from_i64};

mod counts;
mod ops;
mod shift;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BitError {
    pub status: ElaraStatus,
    pub message: String,
}

impl BitError {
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
}

impl fmt::Display for BitError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for BitError {}

pub struct BitContext<'a> {
    pub alloc: &'a mut GcAllocator,
    pub all_objects: &'a mut *mut GcHeader,
    pub pool: &'a mut InternPool,
    pub gc_color: u8,
}

impl<'a> BitContext<'a> {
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

    pub(super) fn int_value(&mut self, value: i64) -> Result<Value, BitError> {
        let alloc = &mut *self.alloc;
        let all_objects = &mut *self.all_objects;
        let gc_color = self.gc_color;
        val_from_i64(value, || {
            allocate_boxed_i64(alloc, all_objects, gc_color, value)
        })
        .ok_or_else(BitError::oom)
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
pub struct BitModule;

impl BitModule {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    pub(super) fn check_arity(
        function: &str,
        args: &[Value],
        expected: usize,
    ) -> Result<(), BitError> {
        if args.len() == expected {
            return Ok(());
        }
        let argument = if expected == 1 {
            "argument"
        } else {
            "arguments"
        };
        Err(BitError::runtime(format!(
            "bit.{function} expects {expected} {argument}"
        )))
    }

    pub(super) fn int_argument(function: &str, value: Value) -> Result<i64, BitError> {
        if !value.is_int() {
            return Err(BitError::runtime(format!(
                "bit.{function} expects int arguments"
            )));
        }
        value
            .to_i64()
            .ok_or_else(|| BitError::runtime(format!("bit.{function} expects int arguments")))
    }
}
