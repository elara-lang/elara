#![allow(clippy::not_unsafe_ptr_arg_deref)]

use core::ffi::c_char;
use core::ptr::null_mut;
use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::ffi::state::{
    ElaraConfig, ElaraState, close_state, default_config, open_with_config_value,
};
use crate::status::ElaraStatus;

mod debug;
mod execution;
mod gc;
mod modules;
mod natives;
mod userdata;
mod values;
pub use debug::*;
pub use execution::*;
pub use gc::*;
pub use modules::*;
pub use natives::*;
pub use userdata::*;
pub use values::*;

pub const ELARA_API_VERSION: u32 = 1;
static ELARA_VERSION_C: &[u8] = b"Elara 1.0.0\0";

#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FfiStatus {
    Ok = 0,
    Yield = 1,
    ErrSyntax = 2,
    ErrRuntime = 3,
    ErrOom = 4,
    ErrGas = 5,
    ErrVerify = 6,
    ErrModule = 7,
    ErrType = 8,
}

impl From<ElaraStatus> for FfiStatus {
    fn from(status: ElaraStatus) -> Self {
        match status {
            ElaraStatus::Ok => Self::Ok,
            ElaraStatus::Yield => Self::Yield,
            ElaraStatus::ErrSyntax => Self::ErrSyntax,
            ElaraStatus::ErrRuntime => Self::ErrRuntime,
            ElaraStatus::ErrOom => Self::ErrOom,
            ElaraStatus::ErrGas => Self::ErrGas,
            ElaraStatus::ErrVerify => Self::ErrVerify,
            ElaraStatus::ErrModule => Self::ErrModule,
            ElaraStatus::ErrType => Self::ErrType,
        }
    }
}

impl From<FfiStatus> for ElaraStatus {
    fn from(status: FfiStatus) -> Self {
        match status {
            FfiStatus::Ok => Self::Ok,
            FfiStatus::Yield => Self::Yield,
            FfiStatus::ErrSyntax => Self::ErrSyntax,
            FfiStatus::ErrRuntime => Self::ErrRuntime,
            FfiStatus::ErrOom => Self::ErrOom,
            FfiStatus::ErrGas => Self::ErrGas,
            FfiStatus::ErrVerify => Self::ErrVerify,
            FfiStatus::ErrModule => Self::ErrModule,
            FfiStatus::ErrType => Self::ErrType,
        }
    }
}

fn catch_default<T>(default: T, body: impl FnOnce() -> T) -> T {
    match catch_unwind(AssertUnwindSafe(body)) {
        Ok(value) => value,
        Err(_) => default,
    }
}

pub(crate) fn ffi_guard<T>(state: *mut ElaraState, default: T, body: impl FnOnce() -> T) -> T {
    match catch_unwind(AssertUnwindSafe(body)) {
        Ok(value) => value,
        Err(_) => {
            if !state.is_null() {
                // SAFETY: `state` is a live pointer supplied by the host caller.
                unsafe { (*state).set_last_error(ElaraStatus::ErrRuntime, "Internal error") };
            }
            default
        }
    }
}

pub(crate) fn set_status_error(
    state: *mut ElaraState,
    status: ElaraStatus,
    message: &str,
) -> FfiStatus {
    if !state.is_null() {
        // SAFETY: `state` is a live pointer supplied by the host caller.
        unsafe { (*state).set_last_error(status, message) };
    }
    FfiStatus::from(status)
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
