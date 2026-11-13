use crate::ffi::c_api::ffi_guard;
use crate::ffi::state::{ElaraState, is_active_ffi_state};
use crate::stdlib::gc::mark_value_from_trace;
use crate::value::Value;

#[unsafe(no_mangle)]
pub extern "C" fn elara_gc_push_root(state: *mut ElaraState, value: Value) {
    ffi_guard(state, (), || {
        if state.is_null() {
            return;
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        unsafe { (*state).host_roots.push(value) };
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_gc_pop_roots(state: *mut ElaraState, count: usize) {
    ffi_guard(state, (), || {
        if state.is_null() {
            return;
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        let state = unsafe { &mut *state };
        let keep = state.host_roots.len().saturating_sub(count);
        state.host_roots.truncate(keep);
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_gc_mark(state: *mut ElaraState, value: Value) {
    ffi_guard(state, (), || {
        if state.is_null() || !is_active_ffi_state(state) {
            return;
        }
        mark_value_from_trace(value);
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_gc_collect(state: *mut ElaraState) {
    ffi_guard(state, (), || {
        if state.is_null() {
            return;
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        let state = unsafe { &mut *state };
        if let Err(error) = state.gc_collect_full() {
            state.set_last_error(error.status, &error.message);
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_gc_step(state: *mut ElaraState, budget_us: u32) -> bool {
    ffi_guard(state, false, || {
        if state.is_null() {
            return false;
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        let state = unsafe { &mut *state };
        match state.gc_step(budget_us) {
            Ok(running) => running,
            Err(error) => {
                state.set_last_error(error.status, &error.message);
                false
            }
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_set_pause_budget(state: *mut ElaraState, budget_us: u32) {
    ffi_guard(state, (), || {
        if state.is_null() {
            return;
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        let state = unsafe { &mut *state };
        state.pause_budget_us = budget_us;
        state.gc.pause_budget_us = budget_us;
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_get_pause_budget(state: *const ElaraState) -> u32 {
    ffi_guard(state.cast_mut(), 0, || {
        if state.is_null() {
            return 0;
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        unsafe { (*state).pause_budget_us }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_set_mem_limit(state: *mut ElaraState, max_bytes: usize) {
    ffi_guard(state, (), || {
        if state.is_null() {
            return;
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        unsafe { (*state).alloc.mem_limit_bytes = max_bytes };
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_get_bytes_allocated(state: *const ElaraState) -> usize {
    ffi_guard(state.cast_mut(), 0, || {
        if state.is_null() {
            return 0;
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        unsafe { (*state).alloc.bytes_allocated }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_set_gas_limit(state: *mut ElaraState, gas: u64) {
    ffi_guard(state, (), || {
        if state.is_null() {
            return;
        }
        let gas = i64::try_from(gas).unwrap_or(i64::MAX);
        // SAFETY: `state` is non-null and points to a live ElaraState.
        unsafe {
            (*state).gas_limit = gas;
            (*state).gas_remaining = gas;
            let active_vm = (*state).active_vm;
            if !active_vm.is_null() {
                let vm = &mut *active_vm.cast::<crate::vm::Vm<'static>>();
                vm.gas_limit = gas;
                vm.gas_remaining = gas;
            }
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_get_gas_remaining(state: *const ElaraState) -> u64 {
    ffi_guard(state.cast_mut(), 0, || {
        if state.is_null() {
            return 0;
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        let remaining = unsafe { (*state).gas_remaining };
        u64::try_from(remaining).unwrap_or(0)
    })
}
