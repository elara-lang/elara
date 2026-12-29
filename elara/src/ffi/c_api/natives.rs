use core::ffi::c_void;
use core::ptr::null_mut;

use crate::ffi::c_api::ffi_guard;
use crate::ffi::state::{ElaraCallContext, ElaraNativeFn, ElaraState};
use crate::status::ElaraStatus;
use crate::value::Value;

#[unsafe(no_mangle)]
pub extern "C" fn elara_val_native_fn(
    state: *mut ElaraState,
    function: Option<ElaraNativeFn>,
    userdata: *mut c_void,
) -> Value {
    ffi_guard(state, Value::NIL, || {
        if state.is_null() {
            return Value::NIL;
        }
        let Some(function) = function else {
            // SAFETY: `state` is non-null and points to a live ElaraState.
            unsafe {
                (*state).set_last_error(ElaraStatus::ErrRuntime, "Invalid native function");
            }
            return Value::NIL;
        };
        // SAFETY: `state` is non-null and points to a live ElaraState.
        unsafe { (*state).new_native_value(function, userdata) }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_argc(context: *const ElaraCallContext) -> u16 {
    ffi_guard(null_mut(), 0, || {
        if context.is_null() {
            return 0;
        }
        // SAFETY: `context` is non-null and points to a live CallContext.
        unsafe { (*context).argc }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_arg(context: *const ElaraCallContext, index: u16) -> Value {
    ffi_guard(null_mut(), Value::NIL, || {
        if context.is_null() {
            return Value::NIL;
        }
        // SAFETY: `context` is non-null and points to a live CallContext.
        let context = unsafe { &*context };
        if index >= context.argc || context.args.is_null() {
            return Value::NIL;
        }
        // SAFETY: `index < argc` and `args` points to `argc` live Value slots.
        unsafe { *context.args.add(index as usize) }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_return(context: *mut ElaraCallContext, value: Value) {
    ffi_guard(null_mut(), (), || {
        if context.is_null() {
            return;
        }
        // SAFETY: `context` is non-null and points to a live CallContext.
        unsafe { (*context).result = value };
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_context_userdata(context: *const ElaraCallContext) -> *mut c_void {
    ffi_guard(null_mut(), null_mut(), || {
        if context.is_null() {
            return null_mut();
        }
        // SAFETY: `context` is non-null and points to a live CallContext.
        unsafe { (*context).userdata }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_set_error(state: *mut ElaraState, error: Value) {
    ffi_guard(state, (), || {
        if state.is_null() {
            return;
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        let state = unsafe { &mut *state };
        if !state.active_context.is_null() {
            // SAFETY: The active context is set by the trampoline and remains
            // live until the native call returns.
            unsafe {
                (*state.active_context).error_payload = Some(error);
            }
        } else {
            state.pending_error = Some(error);
        }
    });
}
