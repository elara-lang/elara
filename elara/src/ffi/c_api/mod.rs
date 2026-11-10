#![allow(clippy::not_unsafe_ptr_arg_deref)]

use core::ffi::c_char;
use core::ptr::null_mut;
use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::ffi::state::{
    ElaraConfig, ElaraState, close_state, default_config, open_with_config_value,
};

pub const ELARA_API_VERSION: u32 = 1;
static ELARA_VERSION_C: &[u8] = b"Elara 1.0.0\0";

fn catch_default<T>(default: T, body: impl FnOnce() -> T) -> T {
    match catch_unwind(AssertUnwindSafe(body)) {
        Ok(value) => value,
        Err(_) => default,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_abi_version() -> u32 {
    catch_default(ELARA_API_VERSION, || ELARA_API_VERSION)
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_version() -> *const c_char {
    catch_default(ELARA_VERSION_C.as_ptr().cast::<c_char>(), || {
        ELARA_VERSION_C.as_ptr().cast::<c_char>()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_default_config() -> ElaraConfig {
    catch_default(default_config(), default_config)
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_open() -> *mut ElaraState {
    catch_default(null_mut(), || open_with_config_value(default_config()))
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_open_with_config(config: *const ElaraConfig) -> *mut ElaraState {
    catch_default(null_mut(), || {
        let config = if config.is_null() {
            default_config()
        } else {
            // SAFETY: The caller passes a valid config pointer or null.
            unsafe { *config }
        };
        open_with_config_value(config)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_close(state: *mut ElaraState) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `state` is either null or a live pointer from `open`.
        unsafe {
            close_state(state);
        }
    }));
}
