use core::ffi::{c_char, c_void};
use core::mem::size_of;
use core::ptr::{NonNull, null, null_mut};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::ffi::CString;

use crate::compiler::{INTRINSIC_MODULE_NAMES, LoadFrame};
use crate::ffi::c_api::FfiStatus;
use crate::gc::{ElaraAllocFn, GcAllocator};
use crate::status::ElaraStatus;
use crate::stdlib::gc::{GcContext, GcError, GcModule, GcPersistent};
use crate::value::{
    GcHeader, InternPool, MetamethodError, ObjArray, ObjBoxedI64, ObjString, ObjTable, ObjType,
    ObjUserdata, UserdataDescriptor, Value, tostring_metamethod, val_from_i64,
};
use crate::vm::{
    DebugState, ELARA_CAP_EMBEDDED_DEFAULT, ErrorState, FiberStatus, ModuleCache, ObjFiber,
    ObjNativeFn, PreludeContext, PreludeRuntime, RaisedError, SuspendedExecution, Vm,
};

pub type ElaraNativeFn = unsafe extern "C" fn(*mut ElaraState, *mut ElaraCallContext) -> FfiStatus;
pub type ElaraFinalizer = unsafe extern "C" fn(*mut ElaraState, *mut c_void, usize);
pub type ElaraTraceFn = unsafe extern "C" fn(*mut ElaraState, *mut c_void);
pub type ElaraModuleLoaderFn = unsafe extern "C" fn(
    *mut ElaraState,
    *const c_char,
    *mut *const u8,
    *mut usize,
    *mut bool,
    *mut c_void,
) -> FfiStatus;
pub type ElaraNativeModuleOpenFn =
    unsafe extern "C" fn(*mut ElaraState, *mut c_void, *mut Value) -> FfiStatus;
pub type ElaraHookFn = unsafe extern "C" fn(*mut ElaraState, *const ElaraDebugEvent, *mut c_void);

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ElaraDebugEvent {
    pub event: u32,
    pub source_name: *const c_char,
    pub fn_name: *const c_char,
    pub line: u32,
    pub frame_depth: u32,
    pub pc_offset: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ElaraFrameInfo {
    pub source_name: *const c_char,
    pub line: u32,
    pub num_params: u16,
    pub num_locals: u16,
    pub is_tail_call: u8,
    pub is_native: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ElaraTraceEntry {
    pub source_name: *const c_char,
    pub fn_name: *const c_char,
    pub line: u32,
    pub pc: u32,
    pub is_native: u8,
    pub omitted_tail_calls: u8,
}

pub const ELARA_HOOK_CALL: u32 = 1 << 0;
pub const ELARA_HOOK_RET: u32 = 1 << 1;
pub const ELARA_HOOK_LINE: u32 = 1 << 2;
pub const ELARA_HOOK_COUNT: u32 = 1 << 3;

struct FfiHookData {
    state: *mut ElaraState,
    function: ElaraHookFn,
    userdata: *mut c_void,
}

unsafe fn ffi_hook_bridge(vm: &mut Vm<'_>, event: &crate::vm::DebugEvent, ud: *mut c_void) {
    if ud.is_null() {
        return;
    }
    // SAFETY: `ud` points to a live FfiHookData descriptor owned by the state.
    let data = unsafe { &*(ud as *const FfiHookData) };
    // SAFETY: The state pointer belongs to the running FFI state.
    unsafe {
        (*data.state).gas_limit = vm.gas_limit;
        (*data.state).gas_remaining = vm.gas_remaining;
    }
    let host_event = ElaraDebugEvent {
        event: event.event,
        source_name: event.source_name.cast::<c_char>(),
        fn_name: event.fn_name.cast::<c_char>(),
        line: event.line,
        frame_depth: event.frame_depth,
        pc_offset: event.pc_offset,
    };
    // SAFETY: The host hook function and userdata are valid for this call.
    unsafe { (data.function)(data.state, &host_event, data.userdata) };
    // SAFETY: The state pointer belongs to the running FFI state.
    unsafe {
        vm.gas_limit = (*data.state).gas_limit;
        vm.gas_remaining = (*data.state).gas_remaining;
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ElaraUserdataDesc {
    pub type_name: *const c_char,
    pub type_tag: u32,
    pub finalize: Option<ElaraFinalizer>,
    pub trace: Option<ElaraTraceFn>,
}

#[derive(Clone, Copy)]
struct FfiUserdataInfo {
    state: *mut ElaraState,
    type_name: *const c_char,
    size: usize,
    finalize: Option<ElaraFinalizer>,
    trace: Option<ElaraTraceFn>,
}

thread_local! {
    static ACTIVE_FFI_STATE: Cell<*mut ElaraState> = const { Cell::new(null_mut()) };
}

pub(crate) fn with_ffi_gc_state<R>(state: *mut ElaraState, body: impl FnOnce() -> R) -> R {
    let previous = ACTIVE_FFI_STATE.with(|slot| slot.replace(state));
    let result = body();
    ACTIVE_FFI_STATE.with(|slot| slot.set(previous));
    result
}

pub(crate) fn is_active_ffi_state(state: *mut ElaraState) -> bool {
    ACTIVE_FFI_STATE.with(|slot| slot.get() == state)
}

fn active_ffi_state() -> *mut ElaraState {
    ACTIVE_FFI_STATE.with(|slot| slot.get())
}

unsafe fn ffi_userdata_finalize_adapter(data: *mut u8, _size: usize) {
    let state = active_ffi_state();
    if state.is_null() {
        return;
    }
    // SAFETY: `state` is the live state hosting the current GC operation.
    let info = unsafe { (*state).userdatas.remove(&(data as usize)) };
    if let Some(info) = info
        && let Some(finalize) = info.finalize
    {
        // SAFETY: The host finalizer pointer and payload belong to this userdata.
        unsafe { finalize(info.state, data.cast::<c_void>(), info.size) };
    }
}

unsafe fn ffi_userdata_trace_adapter(data: *mut u8) {
    let state = active_ffi_state();
    if state.is_null() {
        return;
    }
    // SAFETY: `state` is the live state hosting the current GC operation.
    let info = unsafe { (*state).userdatas.get(&(data as usize)).copied() };
    if let Some(info) = info
        && let Some(trace) = info.trace
    {
        // SAFETY: The host trace callback receives the userdata payload pointer.
        unsafe { trace(info.state, data.cast::<c_void>()) };
    }
}

unsafe fn ffi_emergency_gc(ud: *mut c_void) {
    if ud.is_null() {
        return;
    }
    let state = ud.cast::<ElaraState>();
    with_ffi_gc_state(state, || {
        // SAFETY: `state` is the live state installed as the allocator's ud.
        let state_ref = unsafe { &mut *state };
        let _ = state_ref.run_gc(true, 0);
    });
}

pub struct ElaraCallContext {
    pub state: *mut ElaraState,
    pub args: *const Value,
    pub argc: u16,
    pub result: Value,
    pub userdata: *mut c_void,
    pub error_payload: Option<Value>,
}

struct FfiNativeData {
    state: *mut ElaraState,
    function: ElaraNativeFn,
    userdata: *mut c_void,
}

fn ffi_native_trampoline(
    vm: &mut Vm<'_>,
    args: &[Value],
    data: usize,
) -> Result<Value, RaisedError> {
    if data == 0 {
        return Err(RaisedError::runtime(
            "Invalid native function descriptor",
            Value::NIL,
        ));
    }
    // SAFETY: `data` points to a descriptor owned by the live ElaraState.
    let descriptor = unsafe { &*(data as *const FfiNativeData) };
    let state = descriptor.state;
    if state.is_null() {
        return Err(RaisedError::runtime("Invalid native state", Value::NIL));
    }
    let args_pointer = if args.is_empty() {
        core::ptr::null()
    } else {
        args.as_ptr()
    };
    let argc = u16::try_from(args.len()).unwrap_or(u16::MAX);
    let mut context = ElaraCallContext {
        state,
        args: args_pointer,
        argc,
        result: Value::NIL,
        userdata: descriptor.userdata,
        error_payload: None,
    };
    // SAFETY: `state` is live; the previous context is restored before return.
    let previous_context = unsafe { (*state).active_context };
    // SAFETY: `state` is live and the pending error belongs to this call scope.
    let previous_pending = unsafe { (*state).pending_error.take() };
    // SAFETY: `context` lives on this stack frame for the duration of the call.
    unsafe {
        (*state).active_context = &mut context;
    }
    vm.c_boundary_depth = vm.c_boundary_depth.saturating_add(1);
    // SAFETY: `state` is live; sync fuel at the native callback boundary.
    unsafe {
        (*state).gas_limit = vm.gas_limit;
        (*state).gas_remaining = vm.gas_remaining;
    }
    // SAFETY: The host function pointer and context are valid for this call.
    let status = unsafe { (descriptor.function)(state, &mut context) };
    // SAFETY: `state` is live; propagate any host limit changes back to the VM.
    unsafe {
        vm.gas_limit = (*state).gas_limit;
        vm.gas_remaining = (*state).gas_remaining;
    }
    vm.c_boundary_depth = vm.c_boundary_depth.saturating_sub(1);
    let context_error = context.error_payload.take();
    // SAFETY: `state` is live; restore the previous call scope state.
    let state_error = unsafe { (*state).pending_error.take() };
    // SAFETY: `state` is live; restore the previous call scope state.
    unsafe {
        (*state).active_context = previous_context;
        (*state).pending_error = previous_pending;
    }
    let internal_status: ElaraStatus = status.into();
    if internal_status == ElaraStatus::Ok {
        return Ok(context.result);
    }
    let explicit = context_error.or(state_error);
    let (payload, message) = match explicit {
        Some(value) => {
            let message = if value.is_obj_type(ObjType::String) {
                // SAFETY: The value tag was verified as ObjType::String.
                let bytes = unsafe { (*value.as_obj().cast::<ObjString>()).as_bytes() };
                String::from_utf8_lossy(bytes).into_owned()
            } else if value.is_nil() {
                "Native error".to_string()
            } else {
                String::new()
            };
            (value, message)
        }
        None => {
            let value = vm.new_string(b"Native error").unwrap_or(Value::NIL);
            (value, "Native error".to_string())
        }
    };
    Err(RaisedError::at(internal_status, message, payload))
}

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
        capabilities: ELARA_CAP_EMBEDDED_DEFAULT,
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
    pub module_frames: Vec<LoadFrame>,
    pub type_names: Vec<CString>,
    pub active_context: *mut ElaraCallContext,
    pub pending_error: Option<Value>,
    #[allow(clippy::vec_box)]
    native_descriptors: Vec<Box<FfiNativeData>>,
    pub gc: GcPersistent,
    userdatas: BTreeMap<usize, FfiUserdataInfo>,
    pub module_cache: ModuleCache,
    pub suspended: Option<SuspendedExecution>,
    pub module_loader: Option<ElaraModuleLoaderFn>,
    pub module_loader_ud: *mut c_void,
    pub native_modules: BTreeMap<String, (ElaraNativeModuleOpenFn, *mut c_void)>,
    pub native_libraries: Vec<(*mut c_void, String)>,
    pub active_vm: *mut c_void,
    pub reentrant_vm_roots: Vec<Vec<Value>>,
    #[allow(clippy::vec_box)]
    debug_hook_descriptors: Vec<Box<FfiHookData>>,
    pub last_dap_snapshot: String,
    trace_cache_entries: Vec<ElaraTraceEntry>,
    trace_strings: Vec<CString>,
    trace_cache_dirty: bool,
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

    pub fn new_native_value(&mut self, function: ElaraNativeFn, userdata: *mut c_void) -> Value {
        let name = self.new_string_value(b"native");
        if name.is_nil() {
            return Value::NIL;
        }
        let state_pointer: *mut ElaraState = self;
        let descriptor = Box::new(FfiNativeData {
            state: state_pointer,
            function,
            userdata,
        });
        let data = (&*descriptor as *const FfiNativeData) as usize;
        self.native_descriptors.push(descriptor);
        let Some(raw) = self.alloc.alloc_bytes(size_of::<ObjNativeFn>()) else {
            self.set_oom();
            return Value::NIL;
        };
        let pointer = raw.as_ptr().cast::<ObjNativeFn>();
        let gc_color = self.gc_color;
        // SAFETY: `raw` is an aligned allocation of `size_of::<ObjNativeFn>()`
        // bytes; linking it prepends a freshly initialized object to all_objects.
        unsafe {
            pointer.write(ObjNativeFn {
                header: GcHeader::new(ObjType::NativeFn, gc_color),
                function: ffi_native_trampoline,
                data,
                name: name.as_obj().cast::<ObjString>(),
            });
            (*pointer).header.next = self.all_objects;
            self.all_objects = pointer.cast::<GcHeader>();
            Value::from_obj(
                NonNull::new_unchecked(pointer.cast::<GcHeader>()),
                ObjType::NativeFn,
            )
        }
    }

    pub fn new_userdata_value(
        &mut self,
        size: usize,
        descriptor: Option<ElaraUserdataDesc>,
    ) -> Option<(Value, *mut u8)> {
        let descriptor = descriptor.unwrap_or(ElaraUserdataDesc {
            type_name: null(),
            type_tag: 0,
            finalize: None,
            trace: None,
        });
        let allocation_size = size.max(1);
        let internal = UserdataDescriptor {
            type_tag: descriptor.type_tag,
            finalize: Some(ffi_userdata_finalize_adapter),
            trace: descriptor
                .trace
                .map(|_| ffi_userdata_trace_adapter as crate::value::UserdataTrace),
        };
        let Some(userdata) = ObjUserdata::new(
            &mut self.alloc,
            &mut self.all_objects,
            self.gc_color,
            allocation_size,
            internal,
        ) else {
            self.set_oom();
            return None;
        };
        // SAFETY: `userdata` is a live ObjUserdata with allocated payload above.
        let payload = unsafe { (*userdata.as_ptr()).payload };
        let key = payload as usize;
        let state_pointer: *mut ElaraState = self;
        self.userdatas.insert(
            key,
            FfiUserdataInfo {
                state: state_pointer,
                type_name: descriptor.type_name,
                size,
                finalize: descriptor.finalize,
                trace: descriptor.trace,
            },
        );
        Some((
            Value::from_obj(userdata.cast::<GcHeader>(), ObjType::Userdata),
            payload,
        ))
    }

    fn gc_roots(&self) -> (Vec<Value>, Vec<Value>, Vec<Value>, Vec<Value>) {
        let mut roots = Vec::new();
        let mut fiber_roots = Vec::new();
        if let Some(header) = NonNull::new(self.root_fiber.cast::<GcHeader>()) {
            fiber_roots.push(Value::from_obj(header, ObjType::Fiber));
        }
        if self.current_fiber != self.root_fiber
            && let Some(header) = NonNull::new(self.current_fiber.cast::<GcHeader>())
        {
            fiber_roots.push(Value::from_obj(header, ObjType::Fiber));
        }
        let mut error_roots = Vec::new();
        let push_string = |ptr: *mut ObjString, values: &mut Vec<Value>| {
            if let Some(header) = NonNull::new(ptr.cast::<GcHeader>()) {
                values.push(Value::from_obj(header, ObjType::String));
            }
        };
        push_string(self.error.oom_string, &mut error_roots);
        push_string(self.error.last_error, &mut error_roots);
        if self.error.last_message.is_obj() {
            error_roots.push(self.error.last_message);
        }
        for entry in self.error.trace_frames.iter().take(self.error.trace_count) {
            push_string(entry.source_name, &mut error_roots);
        }
        if let Some(error) = self.pending_error {
            roots.push(error);
        }
        if let Some(suspended) = &self.suspended {
            if let Some(header) = NonNull::new(suspended.closure.cast::<GcHeader>()) {
                roots.push(Value::from_obj(header, ObjType::Closure));
            }
            roots.extend_from_slice(&suspended.regs);
            roots.extend_from_slice(&suspended.varargs);
        }
        if !self.active_vm.is_null() {
            // SAFETY: The active VM is alive while execution is in progress.
            let vm = unsafe { &*self.active_vm.cast::<Vm<'static>>() };
            roots.extend(vm.gc_root_values());
        }
        for outer_roots in &self.reentrant_vm_roots {
            roots.extend_from_slice(outer_roots);
        }
        roots.extend(self.module_cache.gc_values());
        if !self.active_context.is_null() {
            // SAFETY: The active context lives for the enclosing native call.
            let context = unsafe { &*self.active_context };
            if !context.args.is_null() {
                for index in 0..context.argc as usize {
                    // SAFETY: `args` holds `argc` live Value slots.
                    roots.push(unsafe { *context.args.add(index) });
                }
            }
            if context.result.is_obj() {
                roots.push(context.result);
            }
            if let Some(error) = context.error_payload {
                roots.push(error);
            }
        }
        (roots, fiber_roots, error_roots, self.host_roots.clone())
    }

    fn run_gc(&mut self, collect: bool, budget_us: u32) -> Result<bool, GcError> {
        let (roots, fiber_roots, error_roots, host_roots) = self.gc_roots();
        let mut all_roots = roots.clone();
        all_roots.extend(fiber_roots.iter().copied());
        all_roots.extend(error_roots.iter().copied());
        all_roots.extend(host_roots.iter().copied());
        all_roots.extend(self.module_cache.gc_values());
        let persistent = self.gc.clone();
        let mut context = GcContext::new(
            &mut self.alloc,
            &mut self.all_objects,
            &mut self.pool,
            self.gc_color,
        );
        context.import_persistent(&persistent);
        context.roots = roots;
        context.fiber_roots = fiber_roots;
        context.error_roots = error_roots;
        context.host_roots = host_roots;
        context.shade_roots(&all_roots);
        let result = if collect {
            GcModule::new().collect(&mut context, &[]).map(|_| false)
        } else {
            context.step_with_budget(budget_us)
        };
        let exported = context.export_persistent();
        drop(context);
        self.gc = exported;
        self.gc_color = self.gc.current_white;
        result
    }

    pub fn set_hook_bridge(
        &mut self,
        hook: Option<ElaraHookFn>,
        userdata: *mut c_void,
        mask: u32,
        count_interval: u32,
    ) {
        let active = self.active_vm;
        if let Some(function) = hook
            && mask != 0
        {
            let descriptor = Box::new(FfiHookData {
                state: self as *mut ElaraState,
                function,
                userdata,
            });
            let pointer = (&*descriptor as *const FfiHookData) as *mut c_void;
            self.debug_hook_descriptors.push(descriptor);
            self.debug
                .set_hook(Some(ffi_hook_bridge), pointer, mask, count_interval);
            if !active.is_null() {
                // SAFETY: The active VM is alive while execution is in progress.
                unsafe {
                    (&mut *active.cast::<Vm<'static>>()).set_hook(
                        Some(ffi_hook_bridge),
                        pointer,
                        mask,
                        count_interval,
                    );
                }
            }
        } else {
            self.debug.set_hook(None, null_mut(), 0, 0);
            if !active.is_null() {
                // SAFETY: The active VM is alive while execution is in progress.
                unsafe {
                    (&mut *active.cast::<Vm<'static>>()).set_hook(None, null_mut(), 0, 0);
                }
            }
        }
    }

    pub fn mark_status_ok(&mut self) {
        self.error.last_status = ElaraStatus::Ok;
    }

    pub fn clear_error_trace(&mut self) {
        self.error.trace_count = 0;
        self.error.trace_frames = [crate::vm::TraceEntry::EMPTY; crate::vm::ELARA_MAX_TRACE_FRAMES];
        self.trace_cache_entries.clear();
        self.trace_strings.clear();
        self.trace_cache_dirty = true;
    }

    pub fn trace_entries(&mut self) -> &[ElaraTraceEntry] {
        if self.trace_cache_dirty {
            let mut entries = Vec::with_capacity(self.error.trace_count);
            let mut strings = Vec::new();
            for index in 0..self.error.trace_count {
                let entry = self.error.trace_frames[index];
                let source_name = if entry.source_name.is_null() {
                    null()
                } else {
                    // SAFETY: Non-null trace source names point to live ObjString objects.
                    let bytes = unsafe { (*entry.source_name).as_bytes() };
                    let name = CString::new(bytes).unwrap_or_default();
                    let pointer = name.as_ptr();
                    strings.push(name);
                    pointer
                };
                let fn_name = if entry.fn_name.is_null() || entry.fn_name_len == 0 {
                    null()
                } else {
                    // SAFETY: `fn_name` points to `fn_name_len` bytes owned by the error state.
                    let bytes = unsafe {
                        core::slice::from_raw_parts(entry.fn_name, entry.fn_name_len as usize)
                    };
                    let name = CString::new(bytes).unwrap_or_default();
                    let pointer = name.as_ptr();
                    strings.push(name);
                    pointer
                };
                entries.push(ElaraTraceEntry {
                    source_name,
                    fn_name,
                    line: entry.line,
                    pc: entry.pc,
                    is_native: entry.is_native,
                    omitted_tail_calls: entry.omitted_tail_calls,
                });
            }
            self.trace_strings = strings;
            self.trace_cache_entries = entries;
            self.trace_cache_dirty = false;
        }
        &self.trace_cache_entries
    }

    pub fn record_vm_error(
        &mut self,
        error: &RaisedError,
        frames: &[crate::vm::CapturedTraceFrame],
    ) {
        let mut entries = Vec::with_capacity(frames.len());
        let mut strings = Vec::new();
        for frame in frames {
            let source_name = if frame.source_name.is_null() {
                null()
            } else {
                // SAFETY: Non-null trace source names point to live ObjString objects.
                let bytes = unsafe { (*frame.source_name).as_bytes() };
                let name = CString::new(bytes).unwrap_or_default();
                let pointer = name.as_ptr();
                strings.push(name);
                pointer
            };
            let fn_name = {
                let name = CString::new(frame.fn_name.as_slice()).unwrap_or_default();
                let pointer = name.as_ptr();
                strings.push(name);
                pointer
            };
            entries.push(ElaraTraceEntry {
                source_name,
                fn_name,
                line: frame.line,
                pc: frame.pc,
                is_native: u8::from(frame.is_native),
                omitted_tail_calls: frame.omitted_tail_calls,
            });
        }
        self.trace_strings = strings;
        self.trace_cache_entries = entries;
        self.trace_cache_dirty = false;
        let refs: Vec<crate::vm::ErrorFrame<'_>> = frames
            .iter()
            .map(|frame| crate::vm::ErrorFrame {
                source_name: frame.source_name,
                fn_name: &frame.fn_name,
                is_native: frame.is_native,
                omitted_tail_calls: frame.omitted_tail_calls,
                line: frame.line,
                pc: frame.pc,
            })
            .collect();
        self.error.record_error(error.status, error.payload, &refs);
    }

    pub fn last_error_message(&self) -> String {
        let bytes = if self.last_message.is_empty() {
            &[][..]
        } else {
            let end = self.last_message.len().saturating_sub(1);
            &self.last_message[..end]
        };
        String::from_utf8_lossy(bytes).into_owned()
    }

    pub fn clear_host_callback_error(&mut self) {
        self.pending_error = None;
        self.last_message.clear();
        self.last_message.push(0);
        if !self.active_context.is_null() {
            // SAFETY: The active context remains live for the enclosing native call.
            unsafe {
                (*self.active_context).error_payload = None;
            }
        }
    }

    pub fn take_host_callback_error_message(&mut self) -> Option<String> {
        let mut payload = self.pending_error.take();
        if payload.is_none() && !self.active_context.is_null() {
            // SAFETY: The active context remains live for the enclosing native call.
            payload = unsafe { (*self.active_context).error_payload.take() };
        }
        if let Some(value) = payload
            && value.is_obj_type(ObjType::String)
        {
            // SAFETY: The value tag was verified as ObjType::String.
            let bytes = unsafe { (*value.as_obj().cast::<ObjString>()).as_bytes() };
            let text = String::from_utf8_lossy(bytes).into_owned();
            if !text.is_empty() {
                return Some(text);
            }
        }
        let message = self.last_error_message();
        if message.is_empty() {
            None
        } else {
            Some(message)
        }
    }

    #[must_use]
    pub fn userdata_type_name(&self, payload: *mut u8) -> *const c_char {
        self.userdatas
            .get(&(payload as usize))
            .map_or(null(), |info| info.type_name)
    }

    pub fn gc_collect_full(&mut self) -> Result<(), GcError> {
        let state = self as *mut ElaraState;
        with_ffi_gc_state(state, || self.run_gc(true, 0).map(|_| ()))
    }

    pub fn gc_step(&mut self, budget_us: u32) -> Result<bool, GcError> {
        let state = self as *mut ElaraState;
        with_ffi_gc_state(state, || self.run_gc(false, budget_us))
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

    fn initialize_intrinsic_modules(&mut self) -> bool {
        for name in INTRINSIC_MODULE_NAMES {
            let table = self.new_table_value();
            if !table.is_obj_type(ObjType::Table) {
                return false;
            }
            if self.module_cache.register_intrinsic(*name, table).is_err() {
                return false;
            }
        }
        true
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
        module_frames: Vec::new(),
        type_names: Vec::new(),
        active_context: null_mut(),
        pending_error: None,
        native_descriptors: Vec::new(),
        gc: GcPersistent::new(config.pause_budget_us),
        userdatas: BTreeMap::new(),
        module_cache: ModuleCache::new(config.capabilities),
        suspended: None,
        module_loader: None,
        module_loader_ud: null_mut(),
        native_modules: BTreeMap::new(),
        native_libraries: Vec::new(),
        active_vm: null_mut(),
        reentrant_vm_roots: Vec::new(),
        debug_hook_descriptors: Vec::new(),
        last_dap_snapshot: String::new(),
        trace_cache_entries: Vec::new(),
        trace_strings: Vec::new(),
        trace_cache_dirty: true,
    });
    let state = Box::into_raw(state);
    // SAFETY: `state` is a live ElaraState and its allocator holds the same ud
    // pointer for the duration of the state lifetime.
    unsafe {
        (*state)
            .alloc
            .set_emergency_gc(Some(ffi_emergency_gc), state.cast::<c_void>());
    }
    // SAFETY: `state` is a live state pointer returned by `Box::into_raw`.
    if !unsafe { (*state).initialize_intrinsic_modules() } {
        // SAFETY: `state` was created above and has not been returned yet.
        unsafe {
            close_state(state);
        }
        return null_mut();
    }
    state
}

/// # Safety
/// `state` must be null or a live pointer returned by `open` and not yet closed.
pub unsafe fn close_state(state: *mut ElaraState) {
    if state.is_null() {
        return;
    }
    // SAFETY: The caller passes a pointer returned by open and not yet closed.
    let mut state = unsafe { Box::from_raw(state) };
    let state_pointer = (&mut *state) as *mut ElaraState;
    with_ffi_gc_state(state_pointer, || {
        let alloc = &mut state.alloc;
        let all_objects = &mut state.all_objects;
        let pool = &mut state.pool;
        let mut context = GcContext::new(alloc, all_objects, pool, state.gc_color);
        context.free_all_gc_objects();
    });
    state.pool.clear_buckets(&mut state.alloc);
    state.userdatas.clear();
    crate::ffi::native_so::close_native_libraries(&mut state);
    drop(state);
}
