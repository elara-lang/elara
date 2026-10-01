use core::fmt;
use core::mem::size_of;
use core::ptr::NonNull;

use crate::gc::GcAllocator;
use crate::status::ElaraStatus;
use crate::value::{GcHeader, InternPool, ObjBoxedI64, ObjType, Value, val_from_i64};

mod constants;
mod minmax;
mod predicates;
mod random;
mod rounding;
mod transcendental;

pub use constants::{E, INF, MAX_I48, MAX_INT, MIN_I48, MIN_INT, MathConstants, NAN, PI, TAU};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MathError {
    pub status: ElaraStatus,
    pub message: String,
}

impl MathError {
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

    fn from_table_error(error: crate::value::TableError) -> Self {
        Self {
            status: error.status,
            message: error.message,
        }
    }
}

impl fmt::Display for MathError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for MathError {}

pub struct MathContext<'a> {
    pub alloc: &'a mut GcAllocator,
    pub all_objects: &'a mut *mut GcHeader,
    pub pool: &'a mut InternPool,
    pub gc_color: u8,
}

impl<'a> MathContext<'a> {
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

    pub(super) fn string_value(&mut self, text: &str) -> Result<Value, MathError> {
        let alloc = &mut *self.alloc;
        let all_objects = &mut *self.all_objects;
        let Some(string) =
            self.pool
                .intern_always(alloc, all_objects, self.gc_color, text.as_bytes())
        else {
            return Err(MathError::oom());
        };
        Ok(Value::from_obj(string.cast::<GcHeader>(), ObjType::String))
    }

    pub(super) fn int_value(&mut self, value: i64) -> Result<Value, MathError> {
        let alloc = &mut *self.alloc;
        let all_objects = &mut *self.all_objects;
        let gc_color = self.gc_color;
        val_from_i64(value, || {
            allocate_boxed_i64(alloc, all_objects, gc_color, value)
        })
        .ok_or_else(MathError::oom)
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

#[derive(Debug, Clone)]
pub struct MathModule {
    rng: random::Xoshiro256ss,
}

impl Default for MathModule {
    fn default() -> Self {
        Self::new()
    }
}

impl MathModule {
    #[must_use]
    pub fn new() -> Self {
        Self::with_hash_seed(0)
    }

    #[must_use]
    pub fn with_hash_seed(hash_seed: u64) -> Self {
        let seed = if hash_seed == 0 {
            random::DEFAULT_RANDOM_SEED
        } else {
            hash_seed
        };
        Self {
            rng: random::Xoshiro256ss::from_seed(seed),
        }
    }

    pub(super) fn check_arity(
        function: &str,
        args: &[Value],
        expected: usize,
    ) -> Result<(), MathError> {
        if args.len() == expected {
            return Ok(());
        }
        let argument = if expected == 1 {
            "argument"
        } else {
            "arguments"
        };
        Err(MathError::runtime(format!(
            "math.{function} expects {expected} {argument}"
        )))
    }

    pub(super) fn check_arity_range(
        function: &str,
        args: &[Value],
        min: usize,
        max: usize,
    ) -> Result<(), MathError> {
        if min == max {
            return Self::check_arity(function, args, min);
        }
        if args.len() >= min && args.len() <= max {
            return Ok(());
        }
        Err(MathError::runtime(format!(
            "math.{function} expects {min} or {max} arguments"
        )))
    }

    pub(super) fn number_argument(function: &str, value: Value) -> Result<Value, MathError> {
        if value.is_int() || value.is_float() {
            Ok(value)
        } else {
            Err(MathError::runtime(format!(
                "math.{function} expects a number, got {}",
                crate::types::value_type_name(value)
            )))
        }
    }
}
