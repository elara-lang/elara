use core::ffi::{CStr, c_char, c_void};

use crate::compiler::normalize_module_key;
use crate::ffi::c_api::{FfiStatus, ffi_guard, set_status_error};
use crate::ffi::state::{ElaraModuleLoaderFn, ElaraNativeModuleOpenFn, ElaraState};
use crate::status::ElaraStatus;

#[unsafe(no_mangle)]
pub extern "C" fn elara_set_module_loader(
    state: *mut ElaraState,
    loader: Option<ElaraModuleLoaderFn>,
    ud: *mut c_void,
) {
    ffi_guard(state, (), || {
        if state.is_null() {
            return;
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        unsafe {
            (*state).module_loader = loader;
            (*state).module_loader_ud = ud;
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_add_module_search_dir(
    state: *mut ElaraState,
    dir: *const c_char,
) -> FfiStatus {
    ffi_guard(state, FfiStatus::ErrModule, || {
        if state.is_null() {
            return FfiStatus::ErrModule;
        }
        if dir.is_null() {
            return set_status_error(
                state,
                ElaraStatus::ErrModule,
                "Invalid module search directory",
            );
        }
        // SAFETY: The host passes a valid NUL-terminated directory string.
        let directory = unsafe { CStr::from_ptr(dir) }
            .to_string_lossy()
            .into_owned();
        if directory.is_empty() {
            return set_status_error(
                state,
                ElaraStatus::ErrModule,
                "Invalid module search directory",
            );
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        unsafe { (*state).module_search_dirs.push(directory) };
        FfiStatus::Ok
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_set_module_anchor(state: *mut ElaraState, dir: *const c_char) {
    ffi_guard(state, (), || {
        if state.is_null() {
            return;
        }
        let anchor = if dir.is_null() {
            None
        } else {
            // SAFETY: The host passes a valid NUL-terminated directory string.
            let directory = unsafe { CStr::from_ptr(dir) }
                .to_string_lossy()
                .into_owned();
            if directory.is_empty() {
                None
            } else {
                Some(directory)
            }
        };
        // SAFETY: `state` is non-null and points to a live ElaraState.
        unsafe { (*state).module_anchor = anchor };
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_register_native_module(
    state: *mut ElaraState,
    name: *const c_char,
    open: Option<ElaraNativeModuleOpenFn>,
    ud: *mut c_void,
) {
    ffi_guard(state, (), || {
        if state.is_null() || name.is_null() {
            return;
        }
        let Some(open) = open else {
            return;
        };
        // SAFETY: The host passes a valid NUL-terminated module name.
        let name = unsafe { CStr::from_ptr(name) }.to_string_lossy();
        let name = normalize_module_key(&name);
        if name.is_empty() {
            return;
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        unsafe { (*state).native_modules.insert(name, (open, ud)) };
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_set_args(state: *mut ElaraState, argc: i32, argv: *mut *mut c_char) {
    ffi_guard(state, (), || {
        if state.is_null() || argc < 0 {
            return;
        }
        if argc > 0 && argv.is_null() {
            return;
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        let state = unsafe { &mut *state };
        state.args.clear();
        for index in 0..argc as usize {
            // SAFETY: `index < argc` and `argv` holds `argc` pointers.
            let pointer = unsafe { *argv.add(index) };
            if pointer.is_null() {
                state.args.push(String::new());
            } else {
                // SAFETY: The host passes a valid NUL-terminated argument string.
                let argument = unsafe { CStr::from_ptr(pointer) }.to_string_lossy();
                state.args.push(argument.into_owned());
            }
        }
    });
}
