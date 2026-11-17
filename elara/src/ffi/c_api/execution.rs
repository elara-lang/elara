use core::ffi::{CStr, c_char};
use core::ptr::null_mut;

use crate::compiler::CompileError;
use crate::ffi::c_api::{FfiStatus, ffi_guard, set_status_error};
use crate::ffi::compile::{compile_source_to_proto, encode_compiled_module, entry_frame};
use crate::ffi::state::ElaraState;
use crate::status::ElaraStatus;
use crate::value::{ObjType, Value};
use crate::vm::{FiberStatus, ObjFiber, RaisedError, load_bytecode};

fn c_string_argument(pointer: *const c_char) -> Option<String> {
    if pointer.is_null() {
        return None;
    }
    // SAFETY: The host passes a valid NUL-terminated string pointer.
    Some(
        unsafe { CStr::from_ptr(pointer) }
            .to_string_lossy()
            .into_owned(),
    )
}

fn report_compile_error(state: *mut ElaraState, error: &CompileError) -> FfiStatus {
    let message = format!("{}:{}: {}", error.line, error.column, error.message);
    if !state.is_null() {
        // SAFETY: `state` is non-null and points to a live ElaraState.
        unsafe {
            (*state).clear_error_trace();
        }
    }
    set_status_error(state, error.status, &message)
}

fn finish_execution(
    state: *mut ElaraState,
    result: Result<Value, RaisedError>,
    out_result: *mut Value,
) -> FfiStatus {
    // SAFETY: `state` is non-null and points to a live state.
    let state_ref = unsafe { &mut *state };
    match result {
        Ok(value) => {
            // SAFETY: The caller's optional out pointer is written only when non-null.
            unsafe {
                if !out_result.is_null() {
                    *out_result = value;
                }
            }
            state_ref.mark_status_ok();
            FfiStatus::Ok
        }
        Err(error) if error.status == ElaraStatus::Yield => {
            if !state_ref.active_context.is_null() {
                let message = "Cannot yield across C-FFI call boundary";
                state_ref.suspended = None;
                if !state_ref.root_fiber.is_null() {
                    // SAFETY: The root fiber is owned by the state.
                    unsafe {
                        (*state_ref.root_fiber).status = FiberStatus::Running;
                    }
                }
                state_ref.current_fiber = state_ref.root_fiber;
                state_ref.set_last_error(ElaraStatus::ErrRuntime, message);
                // SAFETY: The caller's optional out pointer is written only when non-null.
                unsafe {
                    if !out_result.is_null() {
                        *out_result = Value::NIL;
                    }
                }
                return FfiStatus::ErrRuntime;
            }
            // SAFETY: The caller's optional out pointer is written only when non-null.
            unsafe {
                if !out_result.is_null() {
                    *out_result = error.payload;
                }
            }
            FfiStatus::Yield
        }
        Err(error) => {
            state_ref.set_last_error(error.status, &error.message);
            // SAFETY: The caller's optional out pointer is written only when non-null.
            unsafe {
                if !out_result.is_null() {
                    *out_result = Value::NIL;
                }
            }
            FfiStatus::from(error.status)
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_compile_to_bytecode(
    state: *mut ElaraState,
    name: *const c_char,
    source: *const c_char,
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
        let Some(name) = c_string_argument(name) else {
            return set_status_error(state, ElaraStatus::ErrRuntime, "null module name");
        };
        let Some(source) = c_string_argument(source) else {
            return set_status_error(state, ElaraStatus::ErrRuntime, "null source");
        };
        // SAFETY: `state` is non-null and points to a live ElaraState.
        let state_ref = unsafe { &mut *state };
        let frame = entry_frame(state_ref);
        let (compiled, proto) = match compile_source_to_proto(state_ref, &name, &source, frame) {
            Ok(result) => result,
            Err(error) => return report_compile_error(state, &error),
        };
        let bytes = match encode_compiled_module(&compiled, proto) {
            Ok(bytes) => bytes,
            Err(error) => return report_compile_error(state, &error),
        };
        // SAFETY: `state` is non-null and points to a live ElaraState.
        let state_ref = unsafe { &mut *state };
        let Some(buffer) = state_ref.alloc.alloc_bytes(bytes.len()) else {
            state_ref.set_oom();
            return FfiStatus::ErrOom;
        };
        // SAFETY: `buffer` owns `bytes.len()` bytes.
        unsafe {
            core::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer.as_ptr(), bytes.len());
            *out_buf = buffer.as_ptr();
            *out_len = bytes.len();
        }
        state_ref.mark_status_ok();
        FfiStatus::Ok
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_free_buffer(state: *mut ElaraState, buf: *mut u8, len: usize) {
    ffi_guard(state, (), || {
        if state.is_null() || buf.is_null() || len == 0 {
            return;
        }
        // SAFETY: The buffer was allocated by `elara_compile_to_bytecode` through the state allocator.
        unsafe {
            (*state).alloc.free_bytes(buf, len);
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_load_bytecode(
    state: *mut ElaraState,
    buf: *const u8,
    len: usize,
    out_closure: *mut Value,
) -> FfiStatus {
    ffi_guard(state, FfiStatus::ErrRuntime, || {
        if state.is_null() {
            return FfiStatus::ErrRuntime;
        }
        if out_closure.is_null() {
            return set_status_error(state, ElaraStatus::ErrRuntime, "null out_closure");
        }
        if buf.is_null() || len == 0 {
            // SAFETY: The caller's out pointer is valid when non-null.
            unsafe {
                *out_closure = Value::NIL;
            }
            return set_status_error(state, ElaraStatus::ErrVerify, "Truncated bytecode header");
        }
        // SAFETY: The host passes `len` readable bytes behind `buf`.
        let bytes = unsafe { core::slice::from_raw_parts(buf, len) };
        // SAFETY: `state` is non-null and points to a live ElaraState.
        let state_ref = unsafe { &mut *state };
        match load_bytecode(
            bytes,
            &mut state_ref.alloc,
            &mut state_ref.all_objects,
            &mut state_ref.pool,
            state_ref.gc_color,
        ) {
            Ok(closure) => {
                // SAFETY: The caller's out pointer is valid when non-null.
                unsafe {
                    *out_closure = closure;
                }
                state_ref.mark_status_ok();
                FfiStatus::Ok
            }
            Err(error) => {
                // SAFETY: The caller's out pointer is valid when non-null.
                unsafe {
                    *out_closure = Value::NIL;
                }
                state_ref.clear_error_trace();
                set_status_error(state, error.status, &error.message)
            }
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_eval(
    state: *mut ElaraState,
    name: *const c_char,
    source: *const c_char,
    out_result: *mut Value,
) -> FfiStatus {
    ffi_guard(state, FfiStatus::ErrRuntime, || {
        if state.is_null() {
            return FfiStatus::ErrRuntime;
        }
        let Some(name) = c_string_argument(name) else {
            return set_status_error(state, ElaraStatus::ErrRuntime, "null module name");
        };
        let Some(source) = c_string_argument(source) else {
            return set_status_error(state, ElaraStatus::ErrRuntime, "null source");
        };
        // SAFETY: `state` is non-null and points to a live ElaraState.
        let state_ref = unsafe { &mut *state };
        let frame = entry_frame(state_ref);
        let (_compiled, proto) =
            match compile_source_to_proto(state_ref, &name, &source, frame.clone()) {
                Ok(result) => result,
                Err(error) => return report_compile_error(state, &error),
            };
        // SAFETY: `state` is non-null and points to a live ElaraState.
        let state_ref = unsafe { &mut *state };
        let closure = match crate::ffi::compile::closure_from_proto(state_ref, proto) {
            Ok(closure) => closure,
            Err(error) => return report_compile_error(state, &error),
        };
        let entry_pushed = frame.is_some();
        if let Some(entry) = frame {
            state_ref.module_frames.push(entry);
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        let result = unsafe { (*state).execute_callable_value(closure, &[]) };
        if entry_pushed {
            // SAFETY: `state` is non-null and points to a live ElaraState.
            unsafe {
                (*state).module_frames.pop();
            }
        }
        finish_execution(state, result, out_result)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_call(
    state: *mut ElaraState,
    callable: Value,
    args: *const Value,
    num_args: u16,
    out_result: *mut Value,
) -> FfiStatus {
    ffi_guard(state, FfiStatus::ErrRuntime, || {
        if state.is_null() {
            return FfiStatus::ErrRuntime;
        }
        let args_slice = if num_args == 0 {
            &[][..]
        } else {
            if args.is_null() {
                return set_status_error(state, ElaraStatus::ErrRuntime, "null args");
            }
            // SAFETY: The host passes `num_args` readable Value slots behind `args`.
            unsafe { core::slice::from_raw_parts(args, num_args as usize) }
        };
        // SAFETY: `state` is non-null and points to a live ElaraState.
        let result = unsafe { (*state).execute_callable_value(callable, args_slice) };
        finish_execution(state, result, out_result)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_resume(
    state: *mut ElaraState,
    fiber: Value,
    args: *const Value,
    num_args: u16,
    out_result: *mut Value,
) -> FfiStatus {
    ffi_guard(state, FfiStatus::ErrRuntime, || {
        if state.is_null() {
            return FfiStatus::ErrRuntime;
        }
        if !fiber.is_obj_type(ObjType::Fiber) {
            return set_status_error(state, ElaraStatus::ErrRuntime, "expected fiber");
        }
        let resume_value = if num_args >= 1 {
            if args.is_null() {
                return set_status_error(state, ElaraStatus::ErrRuntime, "null args");
            }
            // SAFETY: `num_args >= 1` and `args` is non-null.
            unsafe { *args }
        } else {
            Value::NIL
        };
        // SAFETY: The value tag was verified as ObjType::Fiber.
        let fiber_pointer = fiber.as_obj().cast::<ObjFiber>();
        // SAFETY: `state` is non-null and points to a live ElaraState.
        let state_ref = unsafe { &mut *state };
        if fiber_pointer == state_ref.root_fiber {
            if let Some(suspended) = state_ref.suspended.take() {
                let result = state_ref.resume_suspended_value(suspended, resume_value);
                return finish_execution(state, result, out_result);
            }
        }
        // SAFETY: The value tag was verified as ObjType::Fiber.
        let status = unsafe { (*fiber_pointer).status };
        if status != FiberStatus::Suspended {
            return set_status_error(
                state,
                ElaraStatus::ErrRuntime,
                "Cannot resume non-suspended fiber",
            );
        }
        // SAFETY: The value tag was verified as ObjType::Fiber.
        unsafe {
            (*fiber_pointer).status = FiberStatus::Running;
            (*fiber_pointer).resume_value = resume_value;
            (*fiber_pointer).resume_has_value = 1;
        }
        if fiber_pointer == state_ref.root_fiber {
            state_ref.current_fiber = fiber_pointer;
        }
        // SAFETY: The caller's optional out pointer is written only when non-null.
        unsafe {
            if !out_result.is_null() {
                *out_result = resume_value;
            }
        }
        FfiStatus::Ok
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_current_fiber(state: *mut ElaraState) -> Value {
    ffi_guard(state, Value::NIL, || {
        if state.is_null() {
            return Value::NIL;
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        let state_ref = unsafe { &*state };
        let pointer = if state_ref.current_fiber.is_null() {
            state_ref.root_fiber
        } else {
            state_ref.current_fiber
        };
        let Some(header) = core::ptr::NonNull::new(pointer.cast::<crate::value::GcHeader>()) else {
            return Value::NIL;
        };
        Value::from_obj(header, ObjType::Fiber)
    })
}
