use core::ffi::{CStr, c_char, c_void};
use core::ptr::null_mut;
use std::ffi::CString;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use elara::ffi::{ElaraState, FfiStatus};
use elara::status::ElaraStatus;
use elara::value::Value;

const SOURCE_MODULE: &[u8] = b"export const X = 1\n";
const REL_MODULE: &[u8] = b"import \"./child\" as c\nexport const R = 3\n";
const CHILD_MODULE: &[u8] = b"export const C = 4\n";
const ZERO_BYTES: &[u8] = b"ignored";
const RETRY_SOURCE: &[u8] = b"export const R = 7\n";

struct ByteLoaderState {
    keys: Mutex<Vec<String>>,
    bytecode: Vec<u8>,
}

unsafe extern "C" fn byte_loader(
    _state: *mut ElaraState,
    specifier: *const c_char,
    out_bytes: *mut *const u8,
    out_len: *mut usize,
    out_is_bytecode: *mut bool,
    ud: *mut c_void,
) -> FfiStatus {
    // SAFETY: `ud` points to the test-owned loader state during eval.
    let loader = unsafe { &*(ud as *const ByteLoaderState) };
    // SAFETY: The runtime passes a valid NUL-terminated normalized key.
    let key = unsafe { CStr::from_ptr(specifier) }
        .to_string_lossy()
        .into_owned();
    loader.keys.lock().unwrap().push(key.clone());
    let (bytes, length, is_bytecode): (*const u8, usize, bool) = match key.as_str() {
        "host/src" => (SOURCE_MODULE.as_ptr(), SOURCE_MODULE.len(), false),
        "host/bc" => (loader.bytecode.as_ptr(), loader.bytecode.len(), true),
        "host/rel" => (REL_MODULE.as_ptr(), REL_MODULE.len(), false),
        "host/child" => (CHILD_MODULE.as_ptr(), CHILD_MODULE.len(), false),
        "fallback/null" => (core::ptr::null(), 0, false),
        "fallback/zero" => (ZERO_BYTES.as_ptr(), 0, false),
        _ => (core::ptr::null(), 0, false),
    };
    // SAFETY: The runtime passes valid output pointers.
    unsafe {
        *out_bytes = bytes;
        *out_len = length;
        *out_is_bytecode = is_bytecode;
    }
    FfiStatus::Ok
}

fn compile_bytecode(state: *mut ElaraState, name: &str, source: &str) -> Vec<u8> {
    let name = CString::new(name).unwrap();
    let source = CString::new(source).unwrap();
    let mut buffer: *mut u8 = null_mut();
    let mut length = 0usize;
    assert_eq!(
        elara::elara_compile_to_bytecode(
            state,
            name.as_ptr(),
            source.as_ptr(),
            &mut buffer,
            &mut length,
        ),
        FfiStatus::Ok
    );
    let bytes = unsafe { core::slice::from_raw_parts(buffer, length) }.to_vec();
    elara::elara_free_buffer(state, buffer, length);
    bytes
}

fn last_error(state: *mut ElaraState) -> String {
    // SAFETY: `state` is a live state pointer.
    unsafe { CStr::from_ptr(elara::elara_last_error(state)) }
        .to_string_lossy()
        .into_owned()
}

fn write_file(root: &Path, relative: &str, contents: &str) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

fn eval_source(state: *mut ElaraState, source: &CString) -> FfiStatus {
    let name = CString::new("host_loader_test").unwrap();
    let mut result = Value::NIL;
    elara::elara_eval(state, name.as_ptr(), source.as_ptr(), &mut result)
}

pub fn host_byte_loader_resolves_source_and_bytecode_with_normalized_keys_and_fallthrough() {
    let root = std::env::temp_dir().join(format!("elara_host_loader_ok_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    write_file(&root, "fallback/null.ela", "export const N = 5\n");
    write_file(&root, "fallback/zero.ela", "export const Z = 6\n");

    let compile_state = elara::elara_open();
    let bytecode = compile_bytecode(compile_state, "host/bc", "export const B = 2\n");
    elara::elara_close(compile_state);
    let loader_state = ByteLoaderState {
        keys: Mutex::new(Vec::new()),
        bytecode,
    };
    let state = elara::elara_open();
    assert!(!state.is_null());
    let directory = CString::new(root.to_string_lossy().as_ref()).unwrap();
    assert_eq!(
        elara::elara_add_module_search_dir(state, directory.as_ptr()),
        FfiStatus::Ok
    );
    let anchor = CString::new(".").unwrap();
    elara::elara_set_module_anchor(state, anchor.as_ptr());
    elara::elara_set_module_loader(
        state,
        Some(byte_loader),
        (&raw const loader_state).cast_mut().cast::<c_void>(),
    );
    let source = CString::new(
        "import { X } from \"host/src.ela\"\n\
         import { B } from \"host/bc.elac\"\n\
         import { R } from \"host/rel\"\n\
         import { N } from \"fallback/null\"\n\
         import { Z } from \"fallback/zero\"\n",
    )
    .unwrap();
    assert_eq!(
        eval_source(state, &source),
        FfiStatus::Ok,
        "{}",
        last_error(state)
    );
    let keys = loader_state.keys.lock().unwrap().clone();
    for expected in [
        "host/src",
        "host/bc",
        "host/rel",
        "host/child",
        "fallback/null",
        "fallback/zero",
    ] {
        assert!(
            keys.iter().any(|key| key == expected),
            "{expected}: {keys:?}"
        );
    }
    assert!(
        keys.iter()
            .all(|key| !key.contains("..") && !key.contains(".ela") && !key.contains(".elac")),
        "{keys:?}"
    );
    elara::elara_close(state);
    let _ = std::fs::remove_dir_all(&root);
}

struct ErrorLoaderState {
    keys: Mutex<Vec<String>>,
    sentinel_calls: AtomicUsize,
    retry_fail: AtomicBool,
}

unsafe extern "C" fn error_loader(
    state: *mut ElaraState,
    specifier: *const c_char,
    out_bytes: *mut *const u8,
    out_len: *mut usize,
    out_is_bytecode: *mut bool,
    ud: *mut c_void,
) -> FfiStatus {
    // SAFETY: `ud` points to the test-owned loader state during eval.
    let loader = unsafe { &*(ud as *const ErrorLoaderState) };
    // SAFETY: The runtime passes a valid NUL-terminated normalized key.
    let key = unsafe { CStr::from_ptr(specifier) }
        .to_string_lossy()
        .into_owned();
    loader.keys.lock().unwrap().push(key.clone());
    // SAFETY: The output pointers are valid for this callback.
    unsafe {
        *out_bytes = core::ptr::null();
        *out_len = 0;
        *out_is_bytecode = false;
    }
    match key.as_str() {
        "host/missing" | "host/missing2" => FfiStatus::ErrModule,
        "host/custom_missing" => {
            let message = b"host custom missing";
            let value = elara::elara_val_string(state, message.as_ptr().cast(), message.len());
            elara::elara_set_error(state, value);
            FfiStatus::ErrModule
        }
        "host/last_error" => {
            // SAFETY: `state` is the live state passed to the callback.
            unsafe {
                (*state).set_last_error(ElaraStatus::ErrModule, "host last error text");
            }
            FfiStatus::ErrModule
        }
        "host/runtime_fail" => {
            let message = b"host runtime failure";
            let value = elara::elara_val_string(state, message.as_ptr().cast(), message.len());
            elara::elara_set_error(state, value);
            FfiStatus::ErrRuntime
        }
        "host/sentinel" => {
            let call = loader.sentinel_calls.fetch_add(1, Ordering::SeqCst) + 1;
            if call == 2 {
                return FfiStatus::ErrModule;
            }
            // SAFETY: The static buffer is readable for the callback result.
            unsafe {
                *out_bytes = SOURCE_MODULE.as_ptr();
                *out_len = SOURCE_MODULE.len();
                *out_is_bytecode = false;
            }
            FfiStatus::Ok
        }
        "host/retry" if loader.retry_fail.load(Ordering::SeqCst) => FfiStatus::ErrModule,
        "host/retry" => {
            // SAFETY: The static buffer is readable for the callback result.
            unsafe {
                *out_bytes = RETRY_SOURCE.as_ptr();
                *out_len = RETRY_SOURCE.len();
                *out_is_bytecode = false;
            }
            FfiStatus::Ok
        }
        _ => FfiStatus::Ok,
    }
}

fn eval_import(state: *mut ElaraState, key: &str) -> FfiStatus {
    let source = CString::new(format!("import \"{key}\" as m\n")).unwrap();
    eval_source(state, &source)
}

pub fn host_loader_module_error_stops_resolution_and_other_statuses_abort() {
    let root = std::env::temp_dir().join(format!("elara_host_loader_err_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    for key in ["host/missing", "host/runtime_fail", "host/retry"] {
        write_file(&root, &format!("{key}.ela"), "export const F = 1\n");
    }
    let loader_state = ErrorLoaderState {
        keys: Mutex::new(Vec::new()),
        sentinel_calls: AtomicUsize::new(0),
        retry_fail: AtomicBool::new(true),
    };
    let state = elara::elara_open();
    assert!(!state.is_null());
    let directory = CString::new(root.to_string_lossy().as_ref()).unwrap();
    assert_eq!(
        elara::elara_add_module_search_dir(state, directory.as_ptr()),
        FfiStatus::Ok
    );
    elara::elara_set_module_loader(
        state,
        Some(error_loader),
        (&raw const loader_state).cast_mut().cast::<c_void>(),
    );

    assert_eq!(eval_import(state, "host/missing"), FfiStatus::ErrModule);
    assert!(
        last_error(state).contains("Module not found: 'host/missing'"),
        "{}",
        last_error(state)
    );
    assert_eq!(eval_import(state, "host/missing2"), FfiStatus::ErrModule);
    assert!(
        last_error(state).contains("Module not found: 'host/missing2'"),
        "{}",
        last_error(state)
    );
    assert_eq!(
        eval_import(state, "host/custom_missing"),
        FfiStatus::ErrModule
    );
    assert!(last_error(state).contains("host custom missing"));
    assert_eq!(eval_import(state, "host/last_error"), FfiStatus::ErrModule);
    assert!(last_error(state).contains("host last error text"));
    assert_eq!(
        eval_import(state, "host/runtime_fail"),
        FfiStatus::ErrRuntime
    );
    assert!(last_error(state).contains("host runtime failure"));

    assert_eq!(eval_import(state, "host/sentinel"), FfiStatus::ErrModule);
    // SAFETY: `state` is live; failed runtime loads must not leave a sentinel cached.
    assert!(unsafe { (*state).module_cache.cached("host/sentinel") }.is_none());
    assert_eq!(
        eval_import(state, "host/sentinel"),
        FfiStatus::Ok,
        "{}",
        last_error(state)
    );

    assert_eq!(eval_import(state, "host/retry"), FfiStatus::ErrModule);
    loader_state.retry_fail.store(false, Ordering::SeqCst);
    assert_eq!(
        eval_import(state, "host/retry"),
        FfiStatus::Ok,
        "{}",
        last_error(state)
    );
    elara::elara_close(state);
    let _ = std::fs::remove_dir_all(&root);
}
