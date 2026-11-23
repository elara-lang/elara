use core::ffi::{CStr, c_char, c_void};
use std::ffi::CString;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use elara::compiler::INTRINSIC_MODULE_NAMES;
use elara::ffi::{ElaraState, FfiStatus};
use elara::value::Value;
use elara::vm::{ELARA_CAP_ALL, table_is_frozen};

struct ShadowState {
    loader_calls: AtomicUsize,
    native_calls: AtomicUsize,
    loader_keys: Mutex<Vec<String>>,
    cycle: AtomicBool,
    recursive_status: AtomicUsize,
    recursive_message: Mutex<String>,
}

impl ShadowState {
    fn new() -> Self {
        Self {
            loader_calls: AtomicUsize::new(0),
            native_calls: AtomicUsize::new(0),
            loader_keys: Mutex::new(Vec::new()),
            cycle: AtomicBool::new(false),
            recursive_status: AtomicUsize::new(0),
            recursive_message: Mutex::new(String::new()),
        }
    }
}

fn last_error(state: *mut ElaraState) -> String {
    // SAFETY: `state` is a live state pointer.
    unsafe { CStr::from_ptr(elara::elara_last_error(state)) }
        .to_string_lossy()
        .into_owned()
}

fn eval_import(state: *mut ElaraState, key: &str) -> FfiStatus {
    let name = CString::new("intrinsic_resolution").unwrap();
    let source = CString::new(format!("import \"{key}\" as m\n")).unwrap();
    let mut result = Value::NIL;
    elara::elara_eval(state, name.as_ptr(), source.as_ptr(), &mut result)
}

fn write_file(root: &Path, relative: &str, bytes: &[u8]) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, bytes).unwrap();
}

unsafe extern "C" fn native_opener(
    state: *mut ElaraState,
    ud: *mut c_void,
    out_exports: *mut Value,
) -> FfiStatus {
    // SAFETY: `ud` points to the test-owned state during import.
    let data = unsafe { &*(ud as *const ShadowState) };
    data.native_calls.fetch_add(1, Ordering::SeqCst);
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

unsafe extern "C" fn recursive_native_opener(
    state: *mut ElaraState,
    ud: *mut c_void,
    _out_exports: *mut Value,
) -> FfiStatus {
    // SAFETY: `ud` points to the test-owned state during import.
    let data = unsafe { &*(ud as *const ShadowState) };
    let name = CString::new("nested_cycle").unwrap();
    let source = CString::new("import \"cycle_native\" as m\n").unwrap();
    let mut result = Value::NIL;
    let status = elara::elara_eval(state, name.as_ptr(), source.as_ptr(), &mut result);
    data.recursive_status
        .store(status as i32 as usize, Ordering::SeqCst);
    *data.recursive_message.lock().unwrap() = last_error(state);
    FfiStatus::ErrModule
}

unsafe extern "C" fn module_loader(
    _state: *mut ElaraState,
    specifier: *const c_char,
    out_bytes: *mut *const u8,
    out_len: *mut usize,
    out_is_bytecode: *mut bool,
    ud: *mut c_void,
) -> FfiStatus {
    // SAFETY: `ud` points to the test-owned state during eval.
    let data = unsafe { &*(ud as *const ShadowState) };
    data.loader_calls.fetch_add(1, Ordering::SeqCst);
    // SAFETY: The runtime passes a valid NUL-terminated key.
    let key = unsafe { CStr::from_ptr(specifier) }
        .to_string_lossy()
        .into_owned();
    data.loader_keys.lock().unwrap().push(key.clone());
    let source: &[u8] = match key.as_str() {
        "order_loader" => b"export const L = 1\n",
        "cycle/a" if data.cycle.load(Ordering::SeqCst) => {
            b"import \"cycle/b\" as b\nexport const A = 1\n"
        }
        "cycle/a" => b"export const A = 1\n",
        "cycle/b" => b"import \"cycle/a\" as a\nexport const B = 2\n",
        "math" | "string" | "array" | "table" | "bit" | "sys" | "fiber" | "gc" => {
            b"@@ invalid intrinsic shadow source\n"
        }
        _ => b"",
    };
    // SAFETY: The output pointers and returned buffer are valid for the callback.
    unsafe {
        if source.is_empty() {
            *out_bytes = core::ptr::null();
            *out_len = 0;
        } else {
            *out_bytes = source.as_ptr();
            *out_len = source.len();
        }
        *out_is_bytecode = false;
    }
    FfiStatus::Ok
}

fn open_with_search_dir(directory: &CString, capabilities: u32) -> *mut ElaraState {
    let mut config = elara::elara_default_config();
    config.capabilities = capabilities;
    let state = elara::elara_open_with_config(&config);
    assert!(!state.is_null());
    assert_eq!(
        elara::elara_add_module_search_dir(state, directory.as_ptr()),
        FfiStatus::Ok
    );
    let anchor = CString::new(".").unwrap();
    elara::elara_set_module_anchor(state, anchor.as_ptr());
    state
}

fn register_native(state: *mut ElaraState, name: &str, data: &ShadowState) {
    let name = CString::new(name).unwrap();
    elara::elara_register_native_module(
        state,
        name.as_ptr(),
        Some(native_opener),
        (&raw const *data).cast_mut().cast::<c_void>(),
    );
}

pub fn intrinsic_names_shadow_files_native_registry_and_byte_loader() {
    let root = std::env::temp_dir().join(format!("elara_intrinsic_shadow_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    for name in INTRINSIC_MODULE_NAMES {
        write_file(&root, &format!("{name}.ela"), b"@@ invalid file shadow\n");
        write_file(&root, &format!("{name}.so"), b"not an ELF");
    }
    write_file(&root, "order_native.ela", b"@@ invalid native shadow\n");
    write_file(&root, "order_loader.ela", b"@@ invalid loader shadow\n");
    write_file(&root, "order_file.ela", b"export const F = 1\n");
    let directory = CString::new(root.to_string_lossy().as_ref()).unwrap();

    let data = ShadowState::new();
    let state = open_with_search_dir(&directory, ELARA_CAP_ALL);
    for name in INTRINSIC_MODULE_NAMES {
        register_native(state, name, &data);
        let table = unsafe { (*state).module_cache.intrinsic_module(name) }
            .expect("intrinsic table exists");
        assert!(table_is_frozen(table));
        for specifier in [name.to_string(), format!("{name}.ela"), format!("./{name}")] {
            assert_eq!(
                eval_import(state, &specifier),
                FfiStatus::Ok,
                "{specifier}: {}",
                last_error(state)
            );
        }
    }
    assert_eq!(data.native_calls.load(Ordering::SeqCst), 0);
    assert_eq!(data.loader_calls.load(Ordering::SeqCst), 0);
    assert!(data.loader_keys.lock().unwrap().is_empty());

    elara::elara_set_module_loader(
        state,
        Some(module_loader),
        (&raw const data).cast_mut().cast::<c_void>(),
    );
    register_native(state, "order_native", &data);
    assert_eq!(
        eval_import(state, "order_native"),
        FfiStatus::Ok,
        "{}",
        last_error(state)
    );
    assert_eq!(data.native_calls.load(Ordering::SeqCst), 1);
    assert_eq!(data.loader_calls.load(Ordering::SeqCst), 0);
    let native_table = unsafe { (*state).module_cache.cached("order_native") }.expect("cached");
    assert!(table_is_frozen(native_table));

    assert_eq!(
        eval_import(state, "order_loader"),
        FfiStatus::Ok,
        "{}",
        last_error(state)
    );
    assert!(data.loader_calls.load(Ordering::SeqCst) >= 1);
    assert!(
        data.loader_keys
            .lock()
            .unwrap()
            .iter()
            .any(|key| key == "order_loader")
    );
    let loader_table = unsafe { (*state).module_cache.cached("order_loader") }.expect("cached");
    assert!(table_is_frozen(loader_table));
    let loader_before = data.loader_calls.load(Ordering::SeqCst);
    let native_before = data.native_calls.load(Ordering::SeqCst);
    register_native(state, "order_loader", &data);
    assert_eq!(
        eval_import(state, "order_loader"),
        FfiStatus::Ok,
        "{}",
        last_error(state)
    );
    assert_eq!(data.loader_calls.load(Ordering::SeqCst), loader_before);
    assert_eq!(data.native_calls.load(Ordering::SeqCst), native_before);
    assert_eq!(
        unsafe { (*state).module_cache.cached("order_loader") },
        Some(loader_table)
    );

    assert_eq!(
        eval_import(state, "order_file"),
        FfiStatus::Ok,
        "{}",
        last_error(state)
    );
    let file_table = unsafe { (*state).module_cache.cached("order_file") }.expect("cached");
    assert!(table_is_frozen(file_table));

    assert_eq!(eval_import(state, "order_missing"), FfiStatus::ErrModule);
    assert!(
        last_error(state).contains("Module not found: 'order_missing'"),
        "{}",
        last_error(state)
    );
    assert!(unsafe { (*state).module_cache.cached("order_missing") }.is_none());

    data.cycle.store(true, Ordering::SeqCst);
    assert_eq!(eval_import(state, "cycle/a"), FfiStatus::ErrModule);
    assert!(
        last_error(state).contains("Circular module dependency detected: 'cycle/a'"),
        "{}",
        last_error(state)
    );
    assert!(unsafe { (*state).module_cache.cached("cycle/a") }.is_none());
    data.cycle.store(false, Ordering::SeqCst);
    assert_eq!(
        eval_import(state, "cycle/a"),
        FfiStatus::Ok,
        "{}",
        last_error(state)
    );

    let cycle_name = CString::new("cycle_native").unwrap();
    elara::elara_register_native_module(
        state,
        cycle_name.as_ptr(),
        Some(recursive_native_opener),
        (&raw const data).cast_mut().cast::<c_void>(),
    );
    assert_eq!(eval_import(state, "cycle_native"), FfiStatus::ErrModule);
    assert_eq!(
        data.recursive_status.load(Ordering::SeqCst),
        FfiStatus::ErrModule as i32 as usize
    );
    assert!(
        data.recursive_message
            .lock()
            .unwrap()
            .contains("Circular module dependency detected: 'cycle_native'")
    );
    assert!(unsafe { (*state).module_cache.cached("cycle_native") }.is_none());
    elara::elara_close(state);

    let disabled_data = ShadowState::new();
    let disabled = open_with_search_dir(&directory, 0);
    register_native(disabled, "math", &disabled_data);
    elara::elara_set_module_loader(
        disabled,
        Some(module_loader),
        (&raw const disabled_data).cast_mut().cast::<c_void>(),
    );
    assert_eq!(eval_import(disabled, "math"), FfiStatus::ErrModule);
    assert_eq!(
        last_error(disabled),
        "Module 'math' is disabled by sandbox capabilities"
    );
    assert_eq!(disabled_data.native_calls.load(Ordering::SeqCst), 0);
    assert_eq!(disabled_data.loader_calls.load(Ordering::SeqCst), 0);
    elara::elara_close(disabled);
    let _ = std::fs::remove_dir_all(&root);
}
