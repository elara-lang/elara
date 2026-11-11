use core::ffi::{CStr, c_void};
use core::ptr::null_mut;

use crate::ffi::c_api::{ffi_guard, set_status_error};
use crate::ffi::state::{ElaraState, ElaraUserdataDesc};
use crate::status::ElaraStatus;
use crate::value::{ObjType, ObjUserdata, Value};

#[unsafe(no_mangle)]
pub extern "C" fn elara_new_userdata(
    state: *mut ElaraState,
    size: usize,
    descriptor: *const ElaraUserdataDesc,
    out_val: *mut Value,
) -> *mut c_void {
    ffi_guard(state, null_mut(), || {
        if state.is_null() {
            return null_mut();
        }
        if out_val.is_null() {
            set_status_error(state, ElaraStatus::ErrRuntime, "null out_val");
            return null_mut();
        }
        let descriptor = if descriptor.is_null() {
            None
        } else {
            // SAFETY: The caller passes a valid userdata descriptor or null.
            Some(unsafe { *descriptor })
        };
        // SAFETY: `state` is non-null and points to a live ElaraState.
        match unsafe { (*state).new_userdata_value(size, descriptor) } {
            Some((value, payload)) => {
                // SAFETY: The caller supplied a valid non-null out pointer.
                unsafe { *out_val = value };
                payload.cast::<c_void>()
            }
            None => {
                // SAFETY: The caller supplied a valid non-null out pointer.
                unsafe { *out_val = Value::NIL };
                null_mut()
            }
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_check_userdata(
    state: *mut ElaraState,
    value: Value,
    expected_type_tag: u32,
) -> *mut c_void {
    ffi_guard(state, null_mut(), || {
        if state.is_null() {
            return null_mut();
        }
        if !value.is_obj_type(ObjType::Userdata) {
            set_status_error(state, ElaraStatus::ErrType, "expected userdata");
            return null_mut();
        }
        // SAFETY: The value tag was verified as ObjType::Userdata.
        let userdata = unsafe { &*value.as_obj().cast::<ObjUserdata>() };
        if userdata.descriptor.type_tag != expected_type_tag {
            // SAFETY: `state` is non-null and points to a live ElaraState.
            let type_name = unsafe { (*state).userdata_type_name(userdata.payload) };
            if type_name.is_null() {
                set_status_error(state, ElaraStatus::ErrType, "userdata type tag mismatch");
            } else {
                // SAFETY: The host keeps descriptor type-name strings alive.
                let name = unsafe { CStr::from_ptr(type_name) }.to_string_lossy();
                let message = format!("expected {name}");
                set_status_error(state, ElaraStatus::ErrType, &message);
            }
            return null_mut();
        }
        userdata.payload.cast::<c_void>()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_userdata(state: *mut ElaraState, value: Value) -> *mut c_void {
    ffi_guard(state, null_mut(), || {
        if state.is_null() {
            return null_mut();
        }
        if value.is_obj_type(ObjType::Userdata) {
            // SAFETY: The value tag was verified as ObjType::Userdata.
            return unsafe {
                (*value.as_obj().cast::<ObjUserdata>())
                    .payload
                    .cast::<c_void>()
            };
        }
        if value.is_lightud() {
            return value.as_lightud();
        }
        null_mut()
    })
}
