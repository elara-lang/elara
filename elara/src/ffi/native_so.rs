use core::ffi::{c_char, c_int, c_void};
use std::ffi::CString;
use std::path::Path;

use crate::ffi::c_api::FfiStatus;
use crate::ffi::state::ElaraState;
use crate::status::ElaraStatus;
use crate::value::{ObjType, Value};
use crate::vm::ModuleError;

const RTLD_NOW: c_int = 2;
const RTLD_LOCAL: c_int = 0;

#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> c_int;
}

fn open_failed(key: &str) -> ModuleError {
    ModuleError::module(format!("Native library failed to open: '{key}'"))
}

pub(crate) fn open_library(
    path: &Path,
    key: &str,
    state: *mut ElaraState,
) -> Result<Value, ModuleError> {
    let path_bytes = path.to_string_lossy();
    let Ok(path_c) = CString::new(path_bytes.as_bytes()) else {
        return Err(open_failed(key));
    };
    // SAFETY: `path_c` is a valid NUL-terminated path and the flags are valid.
    let handle = unsafe { dlopen(path_c.as_ptr(), RTLD_NOW | RTLD_LOCAL) };
    if handle.is_null() {
        return Err(open_failed(key));
    }
    // SAFETY: `handle` is a valid dlopen handle and the symbol name is NUL-terminated.
    let symbol = unsafe { dlsym(handle, c"elara_open_lib".as_ptr()) };
    if symbol.is_null() {
        // SAFETY: `handle` is a valid handle returned by `dlopen`.
        unsafe {
            dlclose(handle);
        }
        return Err(open_failed(key));
    }
    // SAFETY: The symbol is a function with the documented C ABI.
    let open_lib: unsafe extern "C" fn(*mut ElaraState, *mut Value) -> FfiStatus =
        unsafe { core::mem::transmute(symbol) };
    let mut exports = Value::NIL;
    // SAFETY: `state` is the live state pointer supplied by the FFI runtime.
    unsafe {
        (*state).clear_host_callback_error();
    }
    // SAFETY: The function pointer and state/out pointers follow the ABI contract.
    let status = unsafe { open_lib(state, &mut exports) };
    let status: ElaraStatus = status.into();
    // SAFETY: `state` is still live after the opener returns.
    let state_ref = unsafe { &mut *state };
    if status != ElaraStatus::Ok {
        let error_message = state_ref.take_host_callback_error_message();
        // SAFETY: `handle` is a valid handle and is no longer needed.
        unsafe {
            dlclose(handle);
        }
        return match error_message {
            Some(message) => Err(ModuleError { status, message }),
            None => Err(open_failed(key)),
        };
    }
    if !exports.is_obj_type(ObjType::Table) {
        // SAFETY: `handle` is a valid handle and is no longer needed.
        unsafe {
            dlclose(handle);
        }
        return Err(ModuleError::module(
            "Module did not return an exports table",
        ));
    }
    state_ref.native_libraries.push((handle, key.to_string()));
    Ok(exports)
}

pub(crate) fn close_native_libraries(state: &mut ElaraState) {
    for (handle, _key) in state.native_libraries.drain(..) {
        if !handle.is_null() {
            // SAFETY: The state retained this handle from a successful `dlopen`.
            unsafe {
                dlclose(handle);
            }
        }
    }
}
