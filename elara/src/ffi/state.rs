use core::ffi::{c_char, c_void};
use core::mem::size_of;
use core::ptr::{NonNull, null_mut};
use std::ffi::CString;

use crate::gc::{ElaraAllocFn, GcAllocator};
use crate::status::ElaraStatus;
use crate::stdlib::gc::GcContext;
use crate::value::{
    GcHeader, InternPool, MetamethodError, ObjArray, ObjBoxedI64, ObjTable, ObjType, Value,
    tostring_metamethod, val_from_i64,
};
use crate::vm::{
    DebugState, ELARA_CAP_SAFE_DEFAULT, ELARA_CAP_STDIO, ELARA_CAP_SYS_ENV, ErrorState,
    FiberStatus, ObjFiber, PreludeContext, PreludeRuntime, RaisedError, Vm,
};

fn allocate_boxed_i64(
    alloc: &mut GcAllocator,
    all_objects: &mut *mut GcHeader,
    gc_color: u8,
    value: i64,
) -> Option<NonNull<GcHeader>> {
    let raw = alloc.alloc_bytes(size_of::<ObjBoxedI64>())?;
    let pointer = raw.as_ptr().cast::<ObjBoxedI64>();
    // SAFETY: `raw` is an aligned allocation of `size_of::<ObjBoxedI64>()` bytes;
    // linking it prepends a freshly initialized object to `all_objects`.
    unsafe {
        pointer.write(ObjBoxedI64::new(value, gc_color));
        (*pointer).header.next = *all_objects;
        *all_objects = pointer.cast::<GcHeader>();
        Some(NonNull::new_unchecked(pointer.cast::<GcHeader>()))
    }
}

pub const ELARA_DEFAULT_PAUSE_BUDGET_US: u32 = 500;
pub const ELARA_DEFAULT_HASH_SEED: u64 = 0x9E37_79B9_7F4A_7C15;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ElaraConfig {
    pub alloc_fn: Option<ElaraAllocFn>,
    pub alloc_ud: *mut c_void,
    pub mem_limit_bytes: usize,
    pub gas_limit: u64,
    pub pause_budget_us: u32,
    pub capabilities: u32,
    pub hash_seed: u64,
}

pub fn default_config() -> ElaraConfig {
    ElaraConfig {
        alloc_fn: None,
        alloc_ud: null_mut(),
        mem_limit_bytes: 0,
        gas_limit: 0,
        pause_budget_us: ELARA_DEFAULT_PAUSE_BUDGET_US,
        capabilities: ELARA_CAP_SAFE_DEFAULT | ELARA_CAP_STDIO | ELARA_CAP_SYS_ENV,
        hash_seed: ELARA_DEFAULT_HASH_SEED,
    }
}

pub struct ElaraState {
    pub alloc: GcAllocator,
    pub all_objects: *mut GcHeader,
    pub pool: InternPool,
    pub gc_color: u8,
    pub capabilities: u32,
    pub pause_budget_us: u32,
    pub gas_limit: i64,
    pub gas_remaining: i64,
    pub host_roots: Vec<Value>,
    pub root_fiber: *mut ObjFiber,
    pub current_fiber: *mut ObjFiber,
    pub error: ErrorState,
    pub last_message: Vec<u8>,
    pub debug: DebugState,
    pub args: Vec<String>,
    pub module_search_dirs: Vec<String>,
    pub module_anchor: Option<String>,
    pub type_names: Vec<CString>,
}

impl ElaraState {
    pub fn set_last_error(&mut self, status: ElaraStatus, message: &str) {
        self.error.last_status = status;
        self.last_message.clear();
        self.last_message.extend_from_slice(message.as_bytes());
        self.last_message.push(0);
    }

    pub fn set_oom(&mut self) {
        self.set_last_error(ElaraStatus::ErrOom, "Out of memory");
    }

    pub fn new_string_value(&mut self, bytes: &[u8]) -> Value {
        let alloc = &mut self.alloc;
        let all_objects = &mut self.all_objects;
        let Some(string) = self
            .pool
            .new_string(alloc, all_objects, self.gc_color, bytes)
        else {
            self.set_oom();
            return Value::NIL;
        };
        Value::from_obj(string.cast::<GcHeader>(), ObjType::String)
    }

    pub fn new_int_value(&mut self, value: i64) -> Value {
        let alloc = &mut self.alloc;
        let all_objects = &mut self.all_objects;
        let gc_color = self.gc_color;
        let Some(result) = val_from_i64(value, || {
            allocate_boxed_i64(alloc, all_objects, gc_color, value)
        }) else {
            self.set_oom();
            return Value::NIL;
        };
        result
    }

    pub fn new_array_value(&mut self, capacity_hint: u32) -> Value {
        let Some(array) = ObjArray::new(
            &mut self.alloc,
            &mut self.all_objects,
            self.gc_color,
            capacity_hint as usize,
        ) else {
            self.set_oom();
            return Value::NIL;
        };
        Value::from_obj(array.cast::<GcHeader>(), ObjType::Array)
    }

    pub fn new_table_value(&mut self) -> Value {
        let Some(table) = ObjTable::new(&mut self.alloc, &mut self.all_objects, self.gc_color)
        else {
            self.set_oom();
            return Value::NIL;
        };
        Value::from_obj(table.cast::<GcHeader>(), ObjType::Table)
    }

    pub fn cache_type_name(&mut self, name: &str) -> *const c_char {
        if let Some(existing) = self
            .type_names
            .iter()
            .find(|entry| entry.as_bytes() == name.as_bytes())
        {
            return existing.as_ptr();
        }
        let name = CString::new(name).unwrap_or_default();
        if name.as_bytes().is_empty() {
            return c"".as_ptr();
        }
        let pointer = name.as_ptr();
        self.type_names.push(name);
        pointer
    }

    pub fn format_value(&mut self, value: Value) -> Result<Value, RaisedError> {
        let metamethod = {
            let mut bridge = |callee: Value, args: &[Value]| -> Result<Value, MetamethodError> {
                let mut vm = Vm::new(
                    &mut self.alloc,
                    &mut self.all_objects,
                    &mut self.pool,
                    self.gc_color,
                );
                vm.gas_limit = self.gas_limit;
                vm.gas_remaining = self.gas_remaining;
                vm.execute(callee, args).map_err(|error| MetamethodError {
                    status: error.status,
                    message: error.message,
                })
            };
            tostring_metamethod(value, &mut bridge)
        };
        match metamethod {
            Ok(Some(rendered)) => return Ok(rendered),
            Ok(None) => {}
            Err(error) => return Err(RaisedError::at(error.status, error.message, Value::NIL)),
        }
        let mut context = PreludeContext::new(
            &mut self.alloc,
            &mut self.all_objects,
            &mut self.pool,
            self.gc_color,
        );
        PreludeRuntime::new().format_basic(&mut context, value)
    }

    #[must_use]
    pub fn last_error_pointer(&self) -> *const u8 {
        if self.last_message.is_empty() {
            c"".as_ptr().cast::<u8>()
        } else {
            self.last_message.as_ptr()
        }
    }

    #[must_use]
    pub fn bytes_allocated(&self) -> usize {
        self.alloc.bytes_allocated
    }
}

fn cleanup_heap(alloc: &mut GcAllocator, all_objects: &mut *mut GcHeader, pool: &mut InternPool) {
    {
        let mut context = GcContext::new(alloc, all_objects, pool, 0);
        context.free_all_gc_objects();
    }
    pool.clear_buckets(alloc);
}

pub fn open_with_config_value(config: ElaraConfig) -> *mut ElaraState {
    let mut alloc = match config.alloc_fn {
        Some(callback) => {
            GcAllocator::with_custom(callback, config.alloc_ud, config.mem_limit_bytes)
        }
        None => {
            let mut alloc = GcAllocator::new();
            alloc.mem_limit_bytes = config.mem_limit_bytes;
            alloc
        }
    };
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(config.hash_seed as u32);
    let Some(error) = ErrorState::new(&mut alloc, &mut all_objects, &mut pool) else {
        cleanup_heap(&mut alloc, &mut all_objects, &mut pool);
        return null_mut();
    };
    let Some(fiber) = ObjFiber::new(&mut alloc, &mut all_objects, 0) else {
        cleanup_heap(&mut alloc, &mut all_objects, &mut pool);
        return null_mut();
    };
    let root_fiber = fiber.as_ptr();
    // SAFETY: `root_fiber` is a freshly allocated live ObjFiber.
    unsafe {
        (*root_fiber).status = FiberStatus::Running;
    }
    let gas = i64::try_from(config.gas_limit).unwrap_or(i64::MAX);
    let state = Box::new(ElaraState {
        alloc,
        all_objects,
        pool,
        gc_color: 0,
        capabilities: config.capabilities,
        pause_budget_us: config.pause_budget_us,
        gas_limit: gas,
        gas_remaining: gas,
        host_roots: Vec::new(),
        root_fiber,
        current_fiber: root_fiber,
        error,
        last_message: vec![0],
        debug: DebugState::new(),
        args: Vec::new(),
        module_search_dirs: Vec::new(),
        module_anchor: None,
        type_names: Vec::new(),
    });
    Box::into_raw(state)
}

/// # Safety
/// `state` must be null or a live pointer returned by `open` and not yet closed.
pub unsafe fn close_state(state: *mut ElaraState) {
    if state.is_null() {
        return;
    }
    // SAFETY: The caller passes a pointer returned by open and not yet closed.
    let mut state = unsafe { Box::from_raw(state) };
    {
        let alloc = &mut state.alloc;
        let all_objects = &mut state.all_objects;
        let pool = &mut state.pool;
        let mut context = GcContext::new(alloc, all_objects, pool, state.gc_color);
        context.free_all_gc_objects();
    }
    state.pool.clear_buckets(&mut state.alloc);
    drop(state);
}
