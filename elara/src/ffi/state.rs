use core::ffi::c_void;
use core::ptr::null_mut;

use crate::gc::{ElaraAllocFn, GcAllocator};
use crate::status::ElaraStatus;
use crate::stdlib::gc::GcContext;
use crate::value::{GcHeader, InternPool, Value};
use crate::vm::{
    DebugState, ELARA_CAP_SAFE_DEFAULT, ELARA_CAP_STDIO, ELARA_CAP_SYS_ENV, ErrorState,
    FiberStatus, ObjFiber,
};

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
}

impl ElaraState {
    pub fn set_last_error(&mut self, status: ElaraStatus, message: &str) {
        self.error.last_status = status;
        self.last_message.clear();
        self.last_message.extend_from_slice(message.as_bytes());
        self.last_message.push(0);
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
