use core::ffi::{CStr, c_void};
use core::ptr::null_mut;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use elara::ffi::ElaraConfig;
use elara::gc::default_alloc_fn;
use elara::vm::{ELARA_CAP_SAFE_DEFAULT, ELARA_CAP_STDIO, ELARA_CAP_SYS_ENV};

mod common;
mod stdlib_cases;

static LIVE_BLOCKS: AtomicUsize = AtomicUsize::new(0);
static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static FREES: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn counting_alloc(
    ud: *mut c_void,
    ptr: *mut c_void,
    old_size: usize,
    new_size: usize,
) -> *mut c_void {
    if new_size == 0 {
        if !ptr.is_null() {
            LIVE_BLOCKS.fetch_sub(1, Ordering::SeqCst);
            LIVE_BYTES.fetch_sub(old_size, Ordering::SeqCst);
            FREES.fetch_add(1, Ordering::SeqCst);
        }
        // SAFETY: Forwarded to the default allocator with caller-guaranteed layout.
        return unsafe { default_alloc_fn(ud, ptr, old_size, new_size) };
    }
    // SAFETY: Forwarded to the default allocator with caller-guaranteed layout.
    let result = unsafe { default_alloc_fn(ud, ptr, old_size, new_size) };
    if result.is_null() {
        return result;
    }
    if ptr.is_null() || old_size == 0 {
        LIVE_BLOCKS.fetch_add(1, Ordering::SeqCst);
        LIVE_BYTES.fetch_add(new_size, Ordering::SeqCst);
        ALLOCATIONS.fetch_add(1, Ordering::SeqCst);
    } else if new_size >= old_size {
        LIVE_BYTES.fetch_add(new_size - old_size, Ordering::SeqCst);
    } else {
        LIVE_BYTES.fetch_sub(old_size - new_size, Ordering::SeqCst);
    }
    result
}

fn reset_counters() {
    LIVE_BLOCKS.store(0, Ordering::SeqCst);
    LIVE_BYTES.store(0, Ordering::SeqCst);
    ALLOCATIONS.store(0, Ordering::SeqCst);
    FREES.store(0, Ordering::SeqCst);
}

#[test]
fn ffi_header_compiles_as_c99_and_abi_version_matches_header_macro() {
    let manifest = env!("CARGO_MANIFEST_DIR");
    let include_dir = format!("{manifest}/include");
    let source = r#"
#include "elara.h"
#if ELARA_API_VERSION != 1u
#error "unexpected API version"
#endif
int main(void) {
    elara_Config cfg = elara_default_config();
    elara_State* state = elara_open_with_config(&cfg);
    if (state != 0) {
        elara_close(state);
    }
    return ELARA_API_VERSION == elara_abi_version() ? 0 : 1;
}
"#;
    let source_path =
        std::env::temp_dir().join(format!("elara_ffi_header_{}.c", std::process::id()));
    std::fs::write(&source_path, source).expect("write C source");
    let status = Command::new("cc")
        .args([
            "-std=c99",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-pedantic",
            "-fsyntax-only",
            "-I",
            &include_dir,
        ])
        .arg(&source_path)
        .status()
        .expect("run C compiler");
    let _ = std::fs::remove_file(&source_path);
    assert!(status.success(), "C99 header compilation failed");
    assert_eq!(elara::elara_abi_version(), 1);
    let version = unsafe { CStr::from_ptr(elara::elara_version()) };
    assert_eq!(version.to_str().expect("version UTF-8"), "Elara 1.0.0");
    let config = elara::elara_default_config();
    assert!(config.alloc_fn.is_none());
    assert!(config.alloc_ud.is_null());
    assert_eq!(config.mem_limit_bytes, 0);
    assert_eq!(config.gas_limit, 0);
    assert_eq!(config.pause_budget_us, 500);
    assert_eq!(
        config.capabilities,
        ELARA_CAP_SAFE_DEFAULT | ELARA_CAP_STDIO | ELARA_CAP_SYS_ENV
    );
    assert_eq!(config.hash_seed, 0x9E37_79B9_7F4A_7C15);
}

#[test]
fn ffi_containers_strings_conversions_and_type_predicates_validate_arguments() {
    use elara::ffi::FfiStatus;
    use elara::value::Value;
    use elara::{
        elara_array_get, elara_array_len, elara_array_push, elara_get_bool, elara_is_array,
        elara_is_bool, elara_is_enum, elara_is_fiber, elara_is_float, elara_is_function,
        elara_is_int, elara_is_nil, elara_is_number, elara_is_string, elara_is_struct,
        elara_is_table, elara_is_tuple, elara_is_userdata, elara_new_array, elara_new_table,
        elara_table_get, elara_table_set, elara_to_float, elara_to_int, elara_to_string,
        elara_type_name, elara_val_bool, elara_val_float, elara_val_int, elara_val_nil,
        elara_val_string,
    };

    let state = elara::elara_open();
    assert!(!state.is_null());

    let nil = elara_val_nil();
    let true_value = elara_val_bool(true);
    let small_int = elara_val_int(state, 42);
    let boxed_int = elara_val_int(state, 1_i64 << 50);
    let float_value = elara_val_float(1.5);
    let nan_value = elara_val_float(f64::NAN);
    let short_text = b"hello";
    let long_text = [b'x'; 80];
    let string_value = elara_val_string(state, short_text.as_ptr().cast(), short_text.len());
    let long_value = elara_val_string(state, long_text.as_ptr().cast(), long_text.len());

    assert!(elara_is_nil(nil) && !elara_is_nil(small_int));
    assert!(elara_is_bool(true_value) && elara_get_bool(true_value));
    assert!(!elara_get_bool(small_int));
    assert!(elara_is_int(small_int) && elara_is_int(boxed_int));
    assert_eq!(boxed_int.to_i64(), Some(1_i64 << 50));
    assert!(elara_is_float(float_value) && elara_is_float(nan_value));
    assert!(elara_is_number(small_int) && elara_is_number(float_value));
    assert!(elara_is_string(string_value) && elara_is_string(long_value));
    assert_eq!(
        unsafe { CStr::from_ptr(elara_type_name(state, small_int)) }
            .to_str()
            .unwrap(),
        "int"
    );
    assert_eq!(
        unsafe { CStr::from_ptr(elara_type_name(state, string_value)) }
            .to_str()
            .unwrap(),
        "string"
    );
    assert_eq!(
        unsafe { CStr::from_ptr(elara_type_name(null_mut(), nil)) }
            .to_str()
            .unwrap(),
        ""
    );

    let array = elara_new_array(state, 2);
    assert!(elara_is_array(state, array));
    assert_eq!(elara_array_len(state, array), 0);
    assert_eq!(elara_array_push(state, array, small_int), FfiStatus::Ok);
    assert_eq!(elara_array_push(state, array, string_value), FfiStatus::Ok);
    assert_eq!(elara_array_len(state, array), 2);
    let mut element = Value::NIL;
    assert_eq!(
        elara_array_get(state, array, 1, &mut element),
        FfiStatus::Ok
    );
    assert_eq!(element, string_value);
    assert_eq!(
        elara_array_get(state, array, 2, &mut element),
        FfiStatus::ErrRuntime
    );
    assert_eq!(elara_array_push(state, nil, nil), FfiStatus::ErrType);
    assert_eq!(elara_array_len(state, nil), 0);

    let table = elara_new_table(state);
    assert!(elara_is_table(state, table));
    let key = elara_val_int(state, 7);
    assert_eq!(
        elara_table_set(state, table, key, true_value),
        FfiStatus::Ok
    );
    let mut stored = Value::NIL;
    assert_eq!(
        elara_table_get(state, table, key, &mut stored),
        FfiStatus::Ok
    );
    assert_eq!(stored, true_value);
    assert_eq!(
        elara_table_set(state, table, nil, true_value),
        FfiStatus::ErrRuntime
    );
    assert_eq!(
        elara_table_get(state, nil, key, &mut stored),
        FfiStatus::ErrType
    );
    elara::value::table_freeze(table).expect("freeze table");
    assert_eq!(
        elara_table_set(state, table, key, nil),
        FfiStatus::ErrRuntime
    );

    let mut ok = false;
    assert_eq!(elara_to_int(state, small_int, &mut ok), 42);
    assert!(ok);
    assert_eq!(elara_to_int(state, elara_val_float(3.9), &mut ok), 3);
    assert!(ok);
    let numeric_text = b"0x20";
    let numeric = elara_val_string(state, numeric_text.as_ptr().cast(), numeric_text.len());
    assert_eq!(elara_to_int(state, numeric, &mut ok), 32);
    assert!(ok);
    assert_eq!(elara_to_int(state, nil, &mut ok), 0);
    assert!(!ok);
    assert_eq!(elara_to_float(state, small_int, &mut ok), 42.0);
    assert!(ok);
    let decimal_text = b"2.5";
    let decimal = elara_val_string(state, decimal_text.as_ptr().cast(), decimal_text.len());
    assert_eq!(elara_to_float(state, decimal, &mut ok), 2.5);
    assert!(ok);
    assert_eq!(elara_to_float(state, nil, &mut ok), 0.0);
    assert!(!ok);

    let mut len = 0usize;
    let rendered = elara_to_string(state, small_int, &mut len);
    assert!(!rendered.is_null());
    let bytes = unsafe { core::slice::from_raw_parts(rendered.cast::<u8>(), len) };
    assert_eq!(bytes, b"42");
    assert_eq!(unsafe { *rendered.cast::<u8>().add(len) }, 0);
    let rendered = elara_to_string(state, array, &mut len);
    assert!(!rendered.is_null());
    let bytes = unsafe { core::slice::from_raw_parts(rendered.cast::<u8>(), len) };
    assert_eq!(bytes, b"<array>");
    let rendered = elara_to_string(state, table, &mut len);
    let bytes = unsafe { core::slice::from_raw_parts(rendered.cast::<u8>(), len) };
    assert_eq!(bytes, b"<table>");

    assert!(!elara_is_function(state, array));
    assert!(!elara_is_struct(state, array));
    assert!(!elara_is_enum(state, array));
    assert!(!elara_is_tuple(state, array));
    assert!(!elara_is_fiber(state, array));
    assert!(!elara_is_userdata(state, array));
    assert!(elara_val_int(null_mut(), 1).is_nil());
    assert!(elara_new_array(null_mut(), 0).is_nil());
    assert_eq!(
        elara_array_push(null_mut(), array, small_int),
        FfiStatus::ErrRuntime
    );
    elara::elara_close(state);
}

#[test]
fn ffi_close_frees_everything_and_handles_null_safely() {
    reset_counters();
    elara::elara_close(null_mut());

    let default_state = elara::elara_open();
    assert!(!default_state.is_null());
    elara::elara_close(default_state);

    let mut config: ElaraConfig = elara::elara_default_config();
    config.alloc_fn = Some(counting_alloc);
    let state = elara::elara_open_with_config(&config);
    assert!(!state.is_null());
    assert!(ALLOCATIONS.load(Ordering::SeqCst) > 0);
    assert!(LIVE_BLOCKS.load(Ordering::SeqCst) > 0);
    assert!(LIVE_BYTES.load(Ordering::SeqCst) > 0);
    elara::elara_close(state);
    assert_eq!(LIVE_BLOCKS.load(Ordering::SeqCst), 0);
    assert_eq!(LIVE_BYTES.load(Ordering::SeqCst), 0);
    assert!(FREES.load(Ordering::SeqCst) >= ALLOCATIONS.load(Ordering::SeqCst));

    let null_state = elara::elara_open_with_config(null_mut());
    assert!(!null_state.is_null());
    elara::elara_close(null_state);
    elara::elara_close(null_mut());
}

#[test]
fn sys_env_and_args_require_sys_env_capability_with_exact_messages() {
    stdlib_cases::sys_env::sys_env_and_args_require_sys_env_capability_with_exact_messages();
}
