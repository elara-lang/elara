use core::ffi::{c_char, c_void};
use core::ptr::null_mut;

use crate::ffi::c_api::{FfiStatus, ffi_guard, set_status_error};
use crate::ffi::state::{ElaraFrameInfo, ElaraHookFn, ElaraState, ElaraTraceEntry};
use crate::status::ElaraStatus;
use crate::value::Value;
use crate::vm::{Vm, format_dap_stack_trace};

fn active_vm(state: *mut ElaraState) -> Option<*mut Vm<'static>> {
    // SAFETY: `state` is expected to be a live state pointer.
    let pointer = unsafe { (*state).active_vm };
    if pointer.is_null() {
        None
    } else {
        Some(pointer.cast::<Vm<'static>>())
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_set_hook(
    state: *mut ElaraState,
    hook: Option<ElaraHookFn>,
    ud: *mut c_void,
    mask: u32,
    count_interval: u32,
) {
    ffi_guard(state, (), || {
        if state.is_null() {
            return;
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        unsafe { (*state).set_hook_bridge(hook, ud, mask, count_interval) };
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_debug_get_frame(
    state: *const ElaraState,
    depth: u32,
    out_info: *mut ElaraFrameInfo,
) -> bool {
    ffi_guard(state.cast_mut(), false, || {
        if state.is_null() || out_info.is_null() {
            return false;
        }
        let Some(vm) = active_vm(state.cast_mut()) else {
            return false;
        };
        // SAFETY: The active VM is alive while an FFI hook is running.
        let vm = unsafe { &*vm };
        let Some(info) = vm.debug_get_frame(depth) else {
            return false;
        };
        let result = ElaraFrameInfo {
            source_name: info.source_name.cast::<c_char>(),
            line: info.line,
            num_params: info.num_params,
            num_locals: info.num_locals,
            is_tail_call: info.is_tail_call,
            is_native: info.is_native,
        };
        // SAFETY: The caller supplied a non-null writable out pointer.
        unsafe {
            *out_info = result;
        }
        true
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_debug_get_local(
    state: *const ElaraState,
    depth: u32,
    reg_idx: u16,
    out_val: *mut Value,
) -> bool {
    ffi_guard(state.cast_mut(), false, || {
        if state.is_null() || out_val.is_null() {
            return false;
        }
        let Some(vm) = active_vm(state.cast_mut()) else {
            return false;
        };
        // SAFETY: The active VM is alive while an FFI hook is running.
        let vm = unsafe { &*vm };
        let Some(value) = vm.debug_get_local(depth, reg_idx) else {
            return false;
        };
        // SAFETY: The caller supplied a non-null writable out pointer.
        unsafe {
            *out_val = value;
        }
        true
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_debug_set_local(
    state: *mut ElaraState,
    depth: u32,
    reg_idx: u16,
    value: Value,
) -> bool {
    ffi_guard(state, false, || {
        if state.is_null() {
            return false;
        }
        let Some(vm) = active_vm(state) else {
            return false;
        };
        // SAFETY: The active VM is alive while an FFI hook is running.
        unsafe { (&mut *vm).debug_set_local(depth, reg_idx, value) }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_set_profiler(state: *mut ElaraState, enabled: bool) {
    ffi_guard(state, (), || {
        if state.is_null() {
            return;
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        let state_ref = unsafe { &mut *state };
        state_ref.debug.set_profiler(enabled);
        if let Some(vm) = active_vm(state) {
            // SAFETY: The active VM is alive while execution is in progress.
            unsafe { (&mut *vm).set_profiler(enabled) };
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_get_dap_snapshot(
    state: *mut ElaraState,
    out_buf: *mut *mut u8,
    out_len: *mut usize,
) -> FfiStatus {
    // SAFETY: The caller's optional out pointers are written only when non-null.
    unsafe {
        if !out_buf.is_null() {
            *out_buf = null_mut();
        }
        if !out_len.is_null() {
            *out_len = 0;
        }
    }
    ffi_guard(state, FfiStatus::ErrRuntime, || {
        if state.is_null() {
            return FfiStatus::ErrRuntime;
        }
        if out_buf.is_null() || out_len.is_null() {
            return set_status_error(state, ElaraStatus::ErrRuntime, "null output pointer");
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        let state_ref = unsafe { &mut *state };
        let json = if let Some(vm) = active_vm(state) {
            // SAFETY: The active VM is alive while execution is in progress.
            format_dap_stack_trace(unsafe { &*vm })
        } else if !state_ref.last_dap_snapshot.is_empty() {
            state_ref.last_dap_snapshot.clone()
        } else {
            "{\"stackFrames\":[],\"scopes\":[]}".to_string()
        };
        let Some(buffer) = state_ref.alloc.alloc_bytes(json.len()) else {
            state_ref.set_oom();
            return FfiStatus::ErrOom;
        };
        // SAFETY: `buffer` owns `json.len()` bytes.
        unsafe {
            core::ptr::copy_nonoverlapping(json.as_ptr(), buffer.as_ptr(), json.len());
            *out_buf = buffer.as_ptr();
            *out_len = json.len();
        }
        state_ref.mark_status_ok();
        FfiStatus::Ok
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_last_error(state: *const ElaraState) -> *const c_char {
    ffi_guard(state.cast_mut(), c"".as_ptr(), || {
        if state.is_null() {
            return c"".as_ptr();
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        let state_ref = unsafe { &*state };
        if state_ref.last_message.is_empty() {
            c"".as_ptr()
        } else {
            state_ref.last_message.as_ptr().cast::<c_char>()
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_last_status(state: *const ElaraState) -> FfiStatus {
    ffi_guard(state.cast_mut(), FfiStatus::Ok, || {
        if state.is_null() {
            return FfiStatus::Ok;
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        FfiStatus::from(unsafe { (*state).error.last_status })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_get_trace(
    state: *mut ElaraState,
    out: *mut ElaraTraceEntry,
    capacity: u16,
) -> u16 {
    ffi_guard(state, 0, || {
        if state.is_null() {
            return 0;
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        let state_ref = unsafe { &mut *state };
        let entries = state_ref.trace_entries();
        let total = entries.len().min(u16::MAX as usize) as u16;
        if !out.is_null() && capacity > 0 {
            let count = (capacity as usize).min(entries.len());
            for (index, entry) in entries.iter().take(count).enumerate() {
                // SAFETY: `index < capacity` and `out` holds `capacity` slots.
                unsafe {
                    out.add(index).write(*entry);
                }
            }
        }
        total
    })
}
