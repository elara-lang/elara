use core::ffi::{CStr, c_void};
use core::ptr::{null, null_mut};
use std::ffi::CString;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use elara::ffi::{ElaraNativeModuleOpenFn, ElaraState, FfiStatus};
use elara::status::ElaraStatus;
use elara::value::Value;
use elara::vm::{ELARA_CAP_NATIVE, ELARA_CAP_SAFE_DEFAULT, table_is_frozen};

#[derive(Clone, Copy)]
enum Outcome {
    Table,
    NonTable,
    ErrModuleDefault,
    ErrModuleCustom,
    ErrRuntimeCustom,
    ErrRuntimeDefault,
    ErrLastError,
}

struct OpenerState {
    calls: AtomicUsize,
    last_ud: AtomicUsize,
    outcome: Outcome,
}

impl OpenerState {
    fn new(outcome: Outcome) -> Self {
        Self {
            calls: AtomicUsize::new(0),
            last_ud: AtomicUsize::new(0),
            outcome,
        }
    }
}

fn set_callback_error(state: *mut ElaraState, message: &[u8]) {
    let value = elara::elara_val_string(state, message.as_ptr().cast(), message.len());
    elara::elara_set_error(state, value);
}

unsafe extern "C" fn opener(
    state: *mut ElaraState,
    ud: *mut c_void,
    out_exports: *mut Value,
) -> FfiStatus {
    // SAFETY: `ud` points to the test-owned opener state during import.
    let opener = unsafe { &*(ud as *const OpenerState) };
    opener.calls.fetch_add(1, Ordering::SeqCst);
    opener.last_ud.store(ud as usize, Ordering::SeqCst);
    match opener.outcome {
        Outcome::Table => {
            let table = elara::elara_new_table(state);
            // SAFETY: The runtime passes a valid exports slot.
            unsafe {
                *out_exports = table;
            }
            if elara::elara_is_table(state, table) {
                FfiStatus::Ok
            } else {
                FfiStatus::ErrOom
            }
        }
        Outcome::NonTable => {
            // SAFETY: The runtime passes a valid exports slot.
            unsafe {
                *out_exports = Value::from_i48(7);
            }
            FfiStatus::Ok
        }
        Outcome::ErrModuleDefault => FfiStatus::ErrModule,
        Outcome::ErrModuleCustom => {
            set_callback_error(state, b"native custom error");
            FfiStatus::ErrModule
        }
        Outcome::ErrRuntimeCustom => {
            set_callback_error(state, b"native runtime error");
            FfiStatus::ErrRuntime
        }
        Outcome::ErrRuntimeDefault => FfiStatus::ErrRuntime,
        Outcome::ErrLastError => {
            // SAFETY: `state` is the live state passed to the opener.
            unsafe {
                (*state).set_last_error(ElaraStatus::ErrModule, "opener last error");
            }
            FfiStatus::ErrModule
        }
    }
}

fn register(state: *mut ElaraState, name: &str, opener_state: &OpenerState) {
    let name = CString::new(name).unwrap();
    elara::elara_register_native_module(
        state,
        name.as_ptr(),
        Some(opener as ElaraNativeModuleOpenFn),
        (&raw const *opener_state).cast_mut().cast::<c_void>(),
    );
}

fn last_error(state: *mut ElaraState) -> String {
    // SAFETY: `state` is a live state pointer.
    unsafe { CStr::from_ptr(elara::elara_last_error(state)) }
        .to_string_lossy()
        .into_owned()
}

fn eval_import(state: *mut ElaraState, key: &str) -> FfiStatus {
    let name = CString::new("native_registry_test").unwrap();
    let source = CString::new(format!("import \"{key}\" as m\n")).unwrap();
    let mut result = Value::NIL;
    elara::elara_eval(state, name.as_ptr(), source.as_ptr(), &mut result)
}

fn write_file(root: &Path, relative: &str, contents: &str) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

pub fn native_registry_replaces_openers_loads_without_native_capability_and_validates_tables() {
    let root = std::env::temp_dir().join(format!("elara_native_registry_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    write_file(&root, "open_default_err.ela", "export const F = 1\n");

    let mut config = elara::elara_default_config();
    config.capabilities = ELARA_CAP_SAFE_DEFAULT;
    let state = elara::elara_open_with_config(&config);
    assert!(!state.is_null());
    let capabilities = unsafe { (*state).module_cache.capabilities() };
    assert_eq!(capabilities & ELARA_CAP_NATIVE, 0);
    let directory = CString::new(root.to_string_lossy().as_ref()).unwrap();
    assert_eq!(
        elara::elara_add_module_search_dir(state, directory.as_ptr()),
        FfiStatus::Ok
    );

    let replaced = OpenerState::new(Outcome::Table);
    let replacement = OpenerState::new(Outcome::Table);
    register(state, "native_mod.ela", &replaced);
    register(state, "native_mod", &replacement);
    assert_eq!(
        eval_import(state, "native_mod"),
        FfiStatus::Ok,
        "{}",
        last_error(state)
    );
    assert_eq!(replaced.calls.load(Ordering::SeqCst), 0);
    assert_eq!(replacement.calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        replacement.last_ud.load(Ordering::SeqCst),
        (&raw const replacement) as usize
    );
    let cached = unsafe { (*state).module_cache.cached("native_mod") }.expect("cached");
    assert!(table_is_frozen(cached));
    assert_eq!(
        eval_import(state, "native_mod.elac"),
        FfiStatus::Ok,
        "{}",
        last_error(state)
    );
    assert_eq!(replacement.calls.load(Ordering::SeqCst), 1);

    let invalid = OpenerState::new(Outcome::Table);
    let name = CString::new("invalid").unwrap();
    elara::elara_register_native_module(
        null_mut(),
        name.as_ptr(),
        Some(opener),
        (&raw const invalid).cast_mut().cast::<c_void>(),
    );
    elara::elara_register_native_module(
        state,
        null(),
        Some(opener),
        (&raw const invalid).cast_mut().cast::<c_void>(),
    );
    elara::elara_register_native_module(
        state,
        name.as_ptr(),
        None,
        (&raw const invalid).cast_mut().cast::<c_void>(),
    );
    register(state, "", &invalid);
    register(state, ".ela", &invalid);
    // SAFETY: `state` is live.
    unsafe {
        assert!(!(*state).native_modules.contains_key(""));
        assert!(!(*state).native_modules.contains_key(".ela"));
    }

    let first = OpenerState::new(Outcome::Table);
    let second = OpenerState::new(Outcome::NonTable);
    register(state, "cached_mod", &first);
    assert_eq!(
        eval_import(state, "cached_mod"),
        FfiStatus::Ok,
        "{}",
        last_error(state)
    );
    assert_eq!(first.calls.load(Ordering::SeqCst), 1);
    let first_table = unsafe { (*state).module_cache.cached("cached_mod") }.expect("cached");
    register(state, "cached_mod.ela", &second);
    assert_eq!(
        eval_import(state, "cached_mod"),
        FfiStatus::Ok,
        "{}",
        last_error(state)
    );
    assert_eq!(second.calls.load(Ordering::SeqCst), 0);
    let second_table = unsafe { (*state).module_cache.cached("cached_mod") }.expect("cached");
    assert_eq!(first_table, second_table);

    let bad_table = OpenerState::new(Outcome::NonTable);
    register(state, "bad_table", &bad_table);
    assert_eq!(eval_import(state, "bad_table"), FfiStatus::ErrModule);
    assert!(
        last_error(state).contains("Module did not return an exports table"),
        "{}",
        last_error(state)
    );
    assert!(unsafe { (*state).module_cache.cached("bad_table") }.is_none());
    let fixed_table = OpenerState::new(Outcome::Table);
    register(state, "bad_table", &fixed_table);
    assert_eq!(
        eval_import(state, "bad_table"),
        FfiStatus::Ok,
        "{}",
        last_error(state)
    );

    let default_error = OpenerState::new(Outcome::ErrModuleDefault);
    register(state, "open_default_err", &default_error);
    assert_eq!(eval_import(state, "open_default_err"), FfiStatus::ErrModule);
    assert!(
        last_error(state).contains("Native library failed to open: 'open_default_err'"),
        "{}",
        last_error(state)
    );
    assert!(unsafe { (*state).module_cache.cached("open_default_err") }.is_none());

    let custom_error = OpenerState::new(Outcome::ErrModuleCustom);
    register(state, "open_custom_err", &custom_error);
    assert_eq!(eval_import(state, "open_custom_err"), FfiStatus::ErrModule);
    assert!(
        last_error(state).contains("native custom error"),
        "{}",
        last_error(state)
    );

    let last_error_opener = OpenerState::new(Outcome::ErrLastError);
    register(state, "open_last_err", &last_error_opener);
    assert_eq!(eval_import(state, "open_last_err"), FfiStatus::ErrModule);
    assert!(
        last_error(state).contains("opener last error"),
        "{}",
        last_error(state)
    );

    let runtime_error = OpenerState::new(Outcome::ErrRuntimeCustom);
    register(state, "open_runtime_err", &runtime_error);
    assert_eq!(
        eval_import(state, "open_runtime_err"),
        FfiStatus::ErrRuntime
    );
    assert!(
        last_error(state).contains("native runtime error"),
        "{}",
        last_error(state)
    );

    let runtime_default = OpenerState::new(Outcome::ErrRuntimeDefault);
    register(state, "open_runtime_default", &runtime_default);
    assert_eq!(
        eval_import(state, "open_runtime_default"),
        FfiStatus::ErrModule
    );
    assert!(
        last_error(state).contains("Native library failed to open: 'open_runtime_default'"),
        "{}",
        last_error(state)
    );
    elara::elara_close(state);
    let _ = std::fs::remove_dir_all(&root);
}
