use core::ffi::c_char;
use core::ptr::{null, null_mut};
use core::slice;

use crate::ffi::c_api::{FfiStatus, ffi_guard, set_status_error};
use crate::ffi::state::ElaraState;
use crate::status::ElaraStatus;
use crate::value::{
    ObjArray, ObjString, ObjType, TableError, Value, array_set, table_get, table_set,
    validate_table_key,
};
use crate::vm::prelude::{canonical_type_name, parse_float_text, parse_int_text};

#[unsafe(no_mangle)]
pub extern "C" fn elara_val_nil() -> Value {
    ffi_guard(null_mut(), Value::NIL, || Value::NIL)
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_val_bool(value: bool) -> Value {
    ffi_guard(null_mut(), Value::FALSE, || Value::from_bool(value))
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_val_int(state: *mut ElaraState, value: i64) -> Value {
    ffi_guard(state, Value::NIL, || {
        if state.is_null() {
            return Value::NIL;
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        unsafe { (*state).new_int_value(value) }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_val_float(value: f64) -> Value {
    ffi_guard(null_mut(), Value::NIL, || Value::from_f64(value))
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_val_string(
    state: *mut ElaraState,
    str_ptr: *const c_char,
    len: usize,
) -> Value {
    ffi_guard(state, Value::NIL, || {
        if state.is_null() {
            return Value::NIL;
        }
        if str_ptr.is_null() {
            if len != 0 {
                // SAFETY: `state` is non-null and points to a live ElaraState.
                unsafe {
                    (*state).set_last_error(ElaraStatus::ErrRuntime, "Invalid string pointer");
                }
                return Value::NIL;
            }
            // SAFETY: `state` is non-null and points to a live ElaraState.
            return unsafe { (*state).new_string_value(&[]) };
        }
        // SAFETY: The host passes `len` readable bytes behind `str_ptr`.
        let bytes = unsafe { slice::from_raw_parts(str_ptr.cast::<u8>(), len) };
        // SAFETY: `state` is non-null and points to a live ElaraState.
        unsafe { (*state).new_string_value(bytes) }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_new_array(state: *mut ElaraState, capacity_hint: u32) -> Value {
    ffi_guard(state, Value::NIL, || {
        if state.is_null() {
            return Value::NIL;
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        unsafe { (*state).new_array_value(capacity_hint) }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_array_push(
    state: *mut ElaraState,
    array: Value,
    value: Value,
) -> FfiStatus {
    ffi_guard(state, FfiStatus::ErrRuntime, || {
        if state.is_null() {
            return FfiStatus::ErrRuntime;
        }
        if !array.is_obj_type(ObjType::Array) {
            return set_status_error(state, ElaraStatus::ErrType, "expected array");
        }
        // SAFETY: The value tag was verified as ObjType::Array.
        let pointer = array.as_obj().cast::<ObjArray>();
        let len = unsafe { (*pointer).len };
        // SAFETY: `state` is non-null and points to a live ElaraState; `array` is
        // a live ObjArray.
        let result = unsafe {
            let state = &mut *state;
            array_set(
                array,
                Value::from_i48(i64::from(len)),
                value,
                &mut state.alloc,
            )
        };
        match result {
            Ok(()) => FfiStatus::Ok,
            Err(error) => set_status_error(state, error.status, &error.message),
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_array_len(state: *mut ElaraState, array: Value) -> u32 {
    ffi_guard(state, 0, || {
        if state.is_null() {
            return 0;
        }
        if !array.is_obj_type(ObjType::Array) {
            set_status_error(state, ElaraStatus::ErrType, "expected array");
            return 0;
        }
        // SAFETY: The value tag was verified as ObjType::Array.
        unsafe { (*array.as_obj().cast::<ObjArray>()).len }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_array_get(
    state: *mut ElaraState,
    array: Value,
    index: u32,
    out_val: *mut Value,
) -> FfiStatus {
    ffi_guard(state, FfiStatus::ErrRuntime, || {
        if state.is_null() {
            return FfiStatus::ErrRuntime;
        }
        if out_val.is_null() {
            return set_status_error(state, ElaraStatus::ErrRuntime, "null out_val");
        }
        if !array.is_obj_type(ObjType::Array) {
            return set_status_error(state, ElaraStatus::ErrType, "expected array");
        }
        // SAFETY: The value tag was verified as ObjType::Array.
        let pointer = array.as_obj().cast::<ObjArray>();
        // SAFETY: The value tag was verified as ObjType::Array.
        let (data, len) = unsafe { ((*pointer).data, (*pointer).len) };
        if index >= len || data.is_null() {
            return set_status_error(state, ElaraStatus::ErrRuntime, "array index out of bounds");
        }
        // SAFETY: `index < len` and `data` owns `len` initialized Value slots.
        let value = unsafe { *data.add(index as usize) };
        // SAFETY: The caller supplied a valid non-null out pointer.
        unsafe { *out_val = value };
        FfiStatus::Ok
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_new_table(state: *mut ElaraState) -> Value {
    ffi_guard(state, Value::NIL, || {
        if state.is_null() {
            return Value::NIL;
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        unsafe { (*state).new_table_value() }
    })
}

fn table_invoke_unavailable(_callee: Value, _args: &[Value]) -> Result<Value, TableError> {
    Err(TableError {
        status: ElaraStatus::ErrRuntime,
        message: "Cannot invoke metamethod from host".to_string(),
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_table_set(
    state: *mut ElaraState,
    table: Value,
    key: Value,
    value: Value,
) -> FfiStatus {
    ffi_guard(state, FfiStatus::ErrRuntime, || {
        if state.is_null() {
            return FfiStatus::ErrRuntime;
        }
        if !table.is_obj_type(ObjType::Table) {
            return set_status_error(state, ElaraStatus::ErrType, "expected table");
        }
        if let Err(error) = validate_table_key(key) {
            return set_status_error(state, error.status, &error.message);
        }
        let mut invoke = table_invoke_unavailable;
        // SAFETY: `state` is non-null and points to a live ElaraState; `table`
        // is a live ObjTable.
        let result = unsafe {
            let state = &mut *state;
            table_set(table, key, value, &mut state.alloc, &mut invoke)
        };
        match result {
            Ok(()) => FfiStatus::Ok,
            Err(error) => set_status_error(state, error.status, &error.message),
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_table_get(
    state: *mut ElaraState,
    table: Value,
    key: Value,
    out_val: *mut Value,
) -> FfiStatus {
    ffi_guard(state, FfiStatus::ErrRuntime, || {
        if state.is_null() {
            return FfiStatus::ErrRuntime;
        }
        if out_val.is_null() {
            return set_status_error(state, ElaraStatus::ErrRuntime, "null out_val");
        }
        if !table.is_obj_type(ObjType::Table) {
            return set_status_error(state, ElaraStatus::ErrType, "expected table");
        }
        if let Err(error) = validate_table_key(key) {
            return set_status_error(state, error.status, &error.message);
        }
        let mut invoke = table_invoke_unavailable;
        match table_get(table, key, &mut invoke) {
            Ok(value) => {
                // SAFETY: The caller supplied a valid non-null out pointer.
                unsafe { *out_val = value };
                FfiStatus::Ok
            }
            Err(error) => set_status_error(state, error.status, &error.message),
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_type_name(state: *mut ElaraState, value: Value) -> *const c_char {
    ffi_guard(state, c"".as_ptr(), || {
        if state.is_null() {
            return c"".as_ptr();
        }
        let name = canonical_type_name(value);
        // SAFETY: `state` is non-null and points to a live ElaraState.
        unsafe { (*state).cache_type_name(&name) }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_is_nil(value: Value) -> bool {
    ffi_guard(null_mut(), false, || value.is_nil())
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_is_bool(value: Value) -> bool {
    ffi_guard(null_mut(), false, || value.is_bool())
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_is_int(value: Value) -> bool {
    ffi_guard(null_mut(), false, || value.is_int())
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_is_float(value: Value) -> bool {
    ffi_guard(null_mut(), false, || value.is_float())
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_is_number(value: Value) -> bool {
    ffi_guard(null_mut(), false, || value.is_number())
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_is_string(value: Value) -> bool {
    ffi_guard(null_mut(), false, || value.is_obj_type(ObjType::String))
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_is_array(state: *mut ElaraState, value: Value) -> bool {
    ffi_guard(state, false, || {
        !state.is_null() && value.is_obj_type(ObjType::Array)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_is_table(state: *mut ElaraState, value: Value) -> bool {
    ffi_guard(state, false, || {
        !state.is_null() && value.is_obj_type(ObjType::Table)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_is_struct(state: *mut ElaraState, value: Value) -> bool {
    ffi_guard(state, false, || {
        !state.is_null() && value.is_obj_type(ObjType::Struct)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_is_enum(state: *mut ElaraState, value: Value) -> bool {
    ffi_guard(state, false, || {
        !state.is_null() && value.is_obj_type(ObjType::Enum)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_is_tuple(state: *mut ElaraState, value: Value) -> bool {
    ffi_guard(state, false, || {
        !state.is_null() && value.is_obj_type(ObjType::Tuple)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_is_function(state: *mut ElaraState, value: Value) -> bool {
    ffi_guard(state, false, || {
        !state.is_null() && matches!(value.obj_type(), Some(ObjType::Closure | ObjType::NativeFn))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_is_fiber(state: *mut ElaraState, value: Value) -> bool {
    ffi_guard(state, false, || {
        !state.is_null() && value.is_obj_type(ObjType::Fiber)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_is_userdata(state: *mut ElaraState, value: Value) -> bool {
    ffi_guard(state, false, || {
        !state.is_null() && (value.is_lightud() || value.is_obj_type(ObjType::Userdata))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_get_bool(value: Value) -> bool {
    ffi_guard(null_mut(), false, || value.is_bool() && value.as_bool())
}

fn with_string_bytes<R>(value: Value, body: impl FnOnce(&[u8]) -> R) -> Option<R> {
    if !value.is_obj_type(ObjType::String) {
        return None;
    }
    // SAFETY: The value tag was verified as ObjType::String; the slice is used
    // only for the duration of `body`.
    let bytes = unsafe { (*value.as_obj().cast::<ObjString>()).as_bytes() };
    Some(body(bytes))
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_to_int(state: *mut ElaraState, value: Value, ok: *mut bool) -> i64 {
    // SAFETY: The caller's optional `ok` pointer is dereferenced only when non-null.
    unsafe {
        if !ok.is_null() {
            *ok = false;
        }
    }
    ffi_guard(state, 0, || {
        if state.is_null() {
            return 0;
        }
        let converted = if value.is_int() {
            value.to_i64()
        } else if value.is_float() {
            let truncated = value.as_f64().trunc();
            if truncated.is_finite()
                && (-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&truncated)
            {
                Some(truncated as i64)
            } else {
                None
            }
        } else {
            with_string_bytes(value, |bytes| {
                std::str::from_utf8(bytes).ok().and_then(parse_int_text)
            })
            .flatten()
        };
        let Some(result) = converted else {
            return 0;
        };
        // SAFETY: The caller's optional `ok` pointer is dereferenced only when non-null.
        unsafe {
            if !ok.is_null() {
                *ok = true;
            }
        }
        result
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_to_float(state: *mut ElaraState, value: Value, ok: *mut bool) -> f64 {
    // SAFETY: The caller's optional `ok` pointer is dereferenced only when non-null.
    unsafe {
        if !ok.is_null() {
            *ok = false;
        }
    }
    ffi_guard(state, 0.0, || {
        if state.is_null() {
            return 0.0;
        }
        let converted = if value.is_float() {
            Some(value.as_f64())
        } else if let Some(integer) = value.to_i64() {
            Some(integer as f64)
        } else {
            with_string_bytes(value, |bytes| {
                std::str::from_utf8(bytes).ok().and_then(parse_float_text)
            })
            .flatten()
        };
        let Some(result) = converted else {
            return 0.0;
        };
        // SAFETY: The caller's optional `ok` pointer is dereferenced only when non-null.
        unsafe {
            if !ok.is_null() {
                *ok = true;
            }
        }
        result
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn elara_to_string(
    state: *mut ElaraState,
    value: Value,
    out_len: *mut usize,
) -> *const c_char {
    // SAFETY: The caller's optional `out_len` pointer is dereferenced only when non-null.
    unsafe {
        if !out_len.is_null() {
            *out_len = 0;
        }
    }
    ffi_guard(state, null(), || {
        if state.is_null() {
            return null();
        }
        // SAFETY: `state` is non-null and points to a live ElaraState.
        let state_ref = unsafe { &mut *state };
        match state_ref.format_value(value) {
            Ok(rendered) => {
                // SAFETY: `format_value` always returns an ObjType::String value.
                let string = rendered.as_obj().cast::<ObjString>();
                // SAFETY: `string` points to a live ObjString with a trailing NUL.
                let (bytes, pointer) = unsafe {
                    let string_ref = &*string;
                    (
                        string_ref.as_bytes().len(),
                        string_ref.payload_ptr().cast::<c_char>(),
                    )
                };
                // SAFETY: The caller's optional `out_len` pointer is dereferenced only when non-null.
                unsafe {
                    if !out_len.is_null() {
                        *out_len = bytes;
                    }
                }
                pointer
            }
            Err(error) => {
                state_ref.set_last_error(error.status, &error.message);
                null()
            }
        }
    })
}
