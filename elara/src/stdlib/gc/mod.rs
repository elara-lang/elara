use core::fmt;
use core::mem::size_of;
use core::ptr::NonNull;
use std::time::Instant;

use crate::gc::{GC_BLACK, GC_WHITE0, GcAllocator};
use crate::status::ElaraStatus;
use crate::value::{GcHeader, InternPool, ObjBoxedI64, ObjTable, Value, val_from_i64};
use crate::vm::ObjUpvalue;

mod collector;
mod mark;
mod sweep;

pub(crate) use mark::mark_value_from_trace;

#[derive(Debug, Clone)]
pub struct GcPersistent {
    pub phase: GcPhase,
    pub current_white: u8,
    pub gc_threshold: usize,
    pub pause_budget_us: u32,
    pub work_units: u64,
    pub work_budget: u64,
    pub pause_multiplier: u32,
    pub gray: Vec<*mut GcHeader>,
    pub gray_again: Vec<*mut GcHeader>,
    pub weak_tables: Vec<*mut ObjTable>,
    pub sweep_current: *mut GcHeader,
    pub sweep_prev: *mut GcHeader,
}

impl GcPersistent {
    #[must_use]
    pub fn new(pause_budget_us: u32) -> Self {
        Self {
            phase: GcPhase::Pause,
            current_white: GC_WHITE0,
            gc_threshold: 0,
            pause_budget_us,
            work_units: 0,
            work_budget: 64 * 1024,
            pause_multiplier: 200,
            gray: Vec::new(),
            gray_again: Vec::new(),
            weak_tables: Vec::new(),
            sweep_current: core::ptr::null_mut(),
            sweep_prev: core::ptr::null_mut(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GcPhase {
    Pause,
    Propagate,
    Atomic,
    Sweep,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GcError {
    pub status: ElaraStatus,
    pub message: String,
}

impl GcError {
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

impl fmt::Display for GcError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for GcError {}

pub type GcState<'a> = GcContext<'a>;

pub struct GcContext<'a> {
    pub alloc: &'a mut GcAllocator,
    pub all_objects: &'a mut *mut GcHeader,
    pub pool: &'a mut InternPool,
    pub gc_color: u8,
    pub roots: Vec<Value>,
    pub fiber_roots: Vec<Value>,
    pub module_roots: Vec<Value>,
    pub error_roots: Vec<Value>,
    pub type_roots: Vec<Value>,
    pub compiler_roots: Vec<Value>,
    pub host_roots: Vec<Value>,
    pub phase: GcPhase,
    pub pause_budget_us: u32,
    pub work_units: u64,
    pub work_budget: u64,
    pub current_white: u8,
    pub gc_threshold: usize,
    pub pause_multiplier: u32,
    pub(super) gray: Vec<*mut GcHeader>,
    pub(super) gray_again: Vec<*mut GcHeader>,
    pub(super) weak_tables: Vec<*mut ObjTable>,
    pub(super) sweep_current: *mut GcHeader,
    pub(super) sweep_prev: *mut GcHeader,
}

impl<'a> GcContext<'a> {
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
            roots: Vec::new(),
            fiber_roots: Vec::new(),
            module_roots: Vec::new(),
            error_roots: Vec::new(),
            type_roots: Vec::new(),
            compiler_roots: Vec::new(),
            host_roots: Vec::new(),
            phase: GcPhase::Pause,
            pause_budget_us: 500,
            work_units: 0,
            work_budget: 64 * 1024,
            current_white: GC_WHITE0,
            gc_threshold: 0,
            pause_multiplier: 200,
            gray: Vec::new(),
            gray_again: Vec::new(),
            weak_tables: Vec::new(),
            sweep_current: core::ptr::null_mut(),
            sweep_prev: core::ptr::null_mut(),
        }
    }

    /// # Safety
    /// `object` must be null or point to a live GC object.
    pub unsafe fn barrier_back_value(&mut self, object: *mut GcHeader, child: Value) {
        if object.is_null() || !child.is_obj() {
            return;
        }
        // SAFETY: `object` and the child header are live GC objects.
        unsafe {
            if (*object).gc_color != GC_BLACK {
                return;
            }
            let child_header = child.as_obj();
            let color = (*child_header).gc_color;
            if color == GC_WHITE0 || color == crate::gc::GC_WHITE1 {
                (*object).gc_color = crate::gc::GC_GRAY;
                self.gray_again.push(object);
            }
        }
    }

    /// # Safety
    /// `parent` must be null or point to a live GC object.
    pub unsafe fn barrier_forward(&mut self, parent: *mut GcHeader, child: Value) {
        if parent.is_null() {
            return;
        }
        // SAFETY: `parent` is a live GC object when non-null.
        if unsafe { (*parent).gc_color } != GC_BLACK {
            return;
        }
        mark::mark_value(child, &mut self.gray);
    }

    /// # Safety
    /// `upvalue` must be null or point to a live upvalue cell.
    pub unsafe fn barrier_forward_upvalue(&mut self, upvalue: *mut ObjUpvalue, value: Value) {
        if upvalue.is_null() {
            return;
        }
        // SAFETY: `upvalue` is a live upvalue cell.
        unsafe {
            self.barrier_forward(upvalue.cast::<GcHeader>(), value);
        }
    }

    pub fn alloc_bytes(&mut self, size: usize) -> Result<NonNull<u8>, GcError> {
        if let Some(pointer) = self.alloc.alloc_bytes(size) {
            return Ok(pointer);
        }
        self.collect_all()?;
        self.alloc.alloc_bytes(size).ok_or_else(GcError::oom)
    }

    pub fn allocate_boxed_i64_value(&mut self, value: i64) -> Result<Value, GcError> {
        let gc_color = self.gc_color;
        {
            let alloc = &mut *self.alloc;
            let all_objects = &mut *self.all_objects;
            if let Some(result) = try_boxed_i64_value(alloc, all_objects, gc_color, value) {
                return Ok(result);
            }
        }
        self.collect_all()?;
        let alloc = &mut *self.alloc;
        let all_objects = &mut *self.all_objects;
        try_boxed_i64_value(alloc, all_objects, gc_color, value).ok_or_else(GcError::oom)
    }

    pub fn set_pause_budget(&mut self, budget_us: u32) {
        self.pause_budget_us = budget_us;
    }

    pub fn import_persistent(&mut self, persistent: &GcPersistent) {
        self.phase = persistent.phase;
        self.current_white = persistent.current_white;
        self.gc_threshold = persistent.gc_threshold;
        self.pause_budget_us = persistent.pause_budget_us;
        self.work_units = persistent.work_units;
        self.work_budget = persistent.work_budget;
        self.pause_multiplier = persistent.pause_multiplier;
        self.gray = persistent.gray.clone();
        self.gray_again = persistent.gray_again.clone();
        self.weak_tables = persistent.weak_tables.clone();
        self.sweep_current = persistent.sweep_current;
        self.sweep_prev = persistent.sweep_prev;
    }

    #[must_use]
    pub fn export_persistent(&self) -> GcPersistent {
        GcPersistent {
            phase: self.phase,
            current_white: self.current_white,
            gc_threshold: self.gc_threshold,
            pause_budget_us: self.pause_budget_us,
            work_units: self.work_units,
            work_budget: self.work_budget,
            pause_multiplier: self.pause_multiplier,
            gray: self.gray.clone(),
            gray_again: self.gray_again.clone(),
            weak_tables: self.weak_tables.clone(),
            sweep_current: self.sweep_current,
            sweep_prev: self.sweep_prev,
        }
    }

    pub fn shade_roots(&mut self, values: &[Value]) {
        for value in values {
            if value.is_obj() {
                mark::mark_header(value.as_obj(), &mut self.gray);
            }
        }
    }

    pub fn step_with_budget(&mut self, budget_us: u32) -> Result<bool, GcError> {
        if self.phase == GcPhase::Pause && (*self.all_objects).is_null() {
            return Ok(false);
        }
        if budget_us == 0 {
            self.advance_one()?;
        } else {
            let started = Instant::now();
            let start_work = self.work_units;
            self.advance_one()?;
            while self.phase != GcPhase::Pause
                && started.elapsed().as_micros() < u128::from(budget_us)
                && (self.work_budget == 0
                    || self.work_units.saturating_sub(start_work) < self.work_budget)
            {
                self.advance_one()?;
            }
        }
        Ok(self.phase != GcPhase::Pause)
    }

    fn int_value(&mut self, value: i64) -> Result<Value, GcError> {
        self.allocate_boxed_i64_value(value)
    }
}

fn try_boxed_i64_value(
    alloc: &mut GcAllocator,
    all_objects: &mut *mut GcHeader,
    gc_color: u8,
    value: i64,
) -> Option<Value> {
    val_from_i64(value, || {
        allocate_boxed_i64(alloc, all_objects, gc_color, value)
    })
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
pub struct GcModule;

impl GcModule {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    fn check_arity(function: &str, args: &[Value], expected: usize) -> Result<(), GcError> {
        if args.len() == expected {
            return Ok(());
        }
        let argument = if expected == 1 {
            "argument"
        } else {
            "arguments"
        };
        Err(GcError::runtime(format!(
            "gc.{function} expects {expected} {argument}"
        )))
    }

    fn check_arity_range(
        function: &str,
        args: &[Value],
        min: usize,
        max: usize,
    ) -> Result<(), GcError> {
        if min == max {
            return Self::check_arity(function, args, min);
        }
        if args.len() >= min && args.len() <= max {
            return Ok(());
        }
        Err(GcError::runtime(format!(
            "gc.{function} expects {min} or {max} arguments"
        )))
    }

    fn int_argument(function: &str, value: Value) -> Result<i64, GcError> {
        if !value.is_int() {
            return Err(GcError::runtime(format!("gc.{function} expects an int")));
        }
        value
            .to_i64()
            .ok_or_else(|| GcError::runtime(format!("gc.{function} expects an int")))
    }

    pub fn collect(&self, context: &mut GcContext<'_>, args: &[Value]) -> Result<Value, GcError> {
        Self::check_arity("collect", args, 0)?;
        context.collect_all()?;
        Ok(Value::NIL)
    }

    pub fn step(&self, context: &mut GcContext<'_>, args: &[Value]) -> Result<Value, GcError> {
        Self::check_arity_range("step", args, 0, 1)?;
        let budget_us = match args.first() {
            Some(value) => {
                let raw = Self::int_argument("step", *value)?;
                raw.clamp(0, i64::from(u32::MAX)) as u32
            }
            None => context.pause_budget_us,
        };
        let running = context.step_with_budget(budget_us)?;
        Ok(Value::from_bool(running))
    }

    pub fn bytes_used(
        &self,
        context: &mut GcContext<'_>,
        args: &[Value],
    ) -> Result<Value, GcError> {
        Self::check_arity("bytes_used", args, 0)?;
        let used = context.alloc.bytes_allocated as i64;
        context.int_value(used)
    }

    pub fn pause_budget(&self, context: &GcContext<'_>, args: &[Value]) -> Result<Value, GcError> {
        Self::check_arity("pause_budget", args, 0)?;
        Ok(Value::from_i48(i64::from(context.pause_budget_us)))
    }

    pub fn set_pause_budget(
        &self,
        context: &mut GcContext<'_>,
        args: &[Value],
    ) -> Result<Value, GcError> {
        Self::check_arity("set_pause_budget", args, 1)?;
        let budget = Self::int_argument("set_pause_budget", args[0])?;
        if budget <= 0 {
            return Err(GcError::runtime(
                "gc.set_pause_budget expects a positive integer",
            ));
        }
        context.pause_budget_us = budget.clamp(1, i64::from(u32::MAX)) as u32;
        Ok(Value::NIL)
    }
}
