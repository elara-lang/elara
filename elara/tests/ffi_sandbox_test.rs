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
