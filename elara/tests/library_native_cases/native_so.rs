use core::ffi::{CStr, c_void};
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use elara::ffi::{ElaraState, ElaraUserdataDesc, FfiStatus};
use elara::value::Value;
use elara::vm::{ELARA_CAP_NATIVE, ELARA_CAP_SAFE_DEFAULT, ELARA_CAP_SYS_ENV, table_is_frozen};

fn last_error(state: *mut ElaraState) -> String {
    // SAFETY: `state` is a live state pointer.
    unsafe { CStr::from_ptr(elara::elara_last_error(state)) }
        .to_string_lossy()
        .into_owned()
}

fn eval_import(state: *mut ElaraState, key: &str) -> FfiStatus {
    let name = CString::new("native_so_test").unwrap();
    let source = CString::new(format!("import \"{key}\" as m\n")).unwrap();
    let mut result = Value::NIL;
    elara::elara_eval(state, name.as_ptr(), source.as_ptr(), &mut result)
}

fn c_path(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
}

fn compile_shared_library(directory: &Path, name: &str, source: &str) -> PathBuf {
    let source_path = directory.join(format!("{name}.c"));
    let library_path = directory.join(format!("{name}.so"));
    std::fs::write(&source_path, source).unwrap();
    let include = format!("{}/include", env!("CARGO_MANIFEST_DIR"));
    let output = Command::new("cc")
        .args(["-shared", "-fPIC", "-I", &include, "-o"])
        .arg(&library_path)
        .arg(&source_path)
        .output()
        .expect("run cc");
    assert!(
        output.status.success(),
        "cc failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    library_path
}

fn valid_library_source(marker: &Path, table: u64) -> String {
    format!(
        "#include <stdio.h>\n\
         #include <stdint.h>\n\
         #include \"elara.h\"\n\
         __attribute__((destructor)) static void elara_test_unload(void) {{\n\
             FILE* f = fopen(\"{}\", \"w\");\n\
             if (f) {{ fputs(\"unloaded\", f); fclose(f); }}\n\
         }}\n\
         elara_Status elara_open_lib(elara_State* S, elara_Value* out_exports) {{\n\
             (void)S;\n\
             *out_exports = (elara_Value)0x{table:016x}ULL;\n\
             return ELARA_OK;\n\
         }}\n",
        c_path(marker)
    )
}

fn marker_only_source(marker: &Path) -> String {
    format!(
        "#include <stdio.h>\n\
         __attribute__((destructor)) static void elara_test_unload(void) {{\n\
             FILE* f = fopen(\"{}\", \"w\");\n\
             if (f) {{ fputs(\"unloaded\", f); fclose(f); }}\n\
         }}\n",
        c_path(marker)
    )
}

fn error_library_source(marker: &Path) -> String {
    format!(
        "#include <stdio.h>\n\
         #include \"elara.h\"\n\
         __attribute__((destructor)) static void elara_test_unload(void) {{\n\
             FILE* f = fopen(\"{}\", \"w\");\n\
             if (f) {{ fputs(\"unloaded\", f); fclose(f); }}\n\
         }}\n\
         elara_Status elara_open_lib(elara_State* S, elara_Value* out_exports) {{\n\
             (void)S; (void)out_exports;\n\
             return ELARA_ERR_MODULE;\n\
         }}\n",
        c_path(marker)
    )
}

fn non_table_library_source(marker: &Path, nil_value: u64) -> String {
    format!(
        "#include <stdio.h>\n\
         #include \"elara.h\"\n\
         __attribute__((destructor)) static void elara_test_unload(void) {{\n\
             FILE* f = fopen(\"{}\", \"w\");\n\
             if (f) {{ fputs(\"unloaded\", f); fclose(f); }}\n\
         }}\n\
         elara_Status elara_open_lib(elara_State* S, elara_Value* out_exports) {{\n\
             (void)S;\n\
             *out_exports = (elara_Value)0x{nil_value:016x}ULL;\n\
             return ELARA_OK;\n\
         }}\n",
        c_path(marker)
    )
}

pub fn native_so_loads_with_capability_is_hidden_without_and_dlcloses_failed_opens() {
    let root = std::env::temp_dir().join(format!("elara_native_so_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let library_dir = root.join("lib");
    std::fs::create_dir_all(&library_dir).unwrap();

    let hidden_marker = root.join("hidden.marker");
    compile_shared_library(
        &library_dir,
        "hidden_so",
        &valid_library_source(&hidden_marker, 0),
    );
    let symbol_marker = root.join("symbol.marker");
    compile_shared_library(
        &library_dir,
        "no_symbol",
        &marker_only_source(&symbol_marker),
    );
    let error_marker = root.join("error.marker");
    compile_shared_library(
        &library_dir,
        "err_return",
        &error_library_source(&error_marker),
    );
    let table_marker = root.join("table.marker");
    compile_shared_library(
        &library_dir,
        "bad_table",
        &non_table_library_source(&table_marker, Value::NIL.0),
    );
    std::fs::write(library_dir.join("broken.so"), b"not an ELF").unwrap();

    let mut hidden_config = elara::elara_default_config();
    hidden_config.capabilities = ELARA_CAP_SAFE_DEFAULT | ELARA_CAP_SYS_ENV;
    let hidden_state = elara::elara_open_with_config(&hidden_config);
    assert!(!hidden_state.is_null());
    let directory = CString::new(library_dir.to_string_lossy().as_ref()).unwrap();
    assert_eq!(
        elara::elara_add_module_search_dir(hidden_state, directory.as_ptr()),
        FfiStatus::Ok
    );
    assert_eq!(eval_import(hidden_state, "hidden_so"), FfiStatus::ErrModule);
    assert!(
        last_error(hidden_state).contains("Module not found: 'hidden_so'"),
        "{}",
        last_error(hidden_state)
    );
    assert!(!hidden_marker.exists());
    elara::elara_close(hidden_state);
    assert!(!hidden_marker.exists());

    let valid_root =
        std::env::temp_dir().join(format!("elara_native_so_valid_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&valid_root);
    let valid_lib = valid_root.join("lib");
    std::fs::create_dir_all(&valid_lib).unwrap();
    let marker = valid_root.join("valid.marker");
    let valid_config = {
        let mut config = elara::elara_default_config();
        config.capabilities = ELARA_CAP_SAFE_DEFAULT | ELARA_CAP_NATIVE;
        config
    };
    let state = elara::elara_open_with_config(&valid_config);
    assert!(!state.is_null());
    let table = elara::elara_new_table(state);
    assert!(elara::elara_is_table(state, table));
    elara::elara_gc_push_root(state, table);
    compile_shared_library(
        &valid_lib,
        "valid_so",
        &valid_library_source(&marker, table.0),
    );
    let valid_directory = CString::new(valid_lib.to_string_lossy().as_ref()).unwrap();
    assert_eq!(
        elara::elara_add_module_search_dir(state, valid_directory.as_ptr()),
        FfiStatus::Ok
    );
    assert_eq!(
        eval_import(state, "valid_so"),
        FfiStatus::Ok,
        "{}",
        last_error(state)
    );
    assert!(!marker.exists());
    assert_eq!(unsafe { (*state).native_libraries.len() }, 1);
    let cached = unsafe { (*state).module_cache.cached("valid_so") }.expect("cached");
    assert!(table_is_frozen(cached));
    elara::elara_close(state);
    assert!(marker.exists(), "close must dlclose retained handles");
    let _ = std::fs::remove_dir_all(&valid_root);

    let failure_config = {
        let mut config = elara::elara_default_config();
        config.capabilities = ELARA_CAP_SAFE_DEFAULT | ELARA_CAP_NATIVE;
        config
    };
    let state = elara::elara_open_with_config(&failure_config);
    assert!(!state.is_null());
    assert_eq!(
        elara::elara_add_module_search_dir(state, directory.as_ptr()),
        FfiStatus::Ok
    );
    for (key, marker) in [
        ("no_symbol", &symbol_marker),
        ("err_return", &error_marker),
        ("bad_table", &table_marker),
    ] {
        assert_eq!(eval_import(state, key), FfiStatus::ErrModule, "{key}");
        let error = last_error(state);
        assert!(
            marker.exists(),
            "{key}: failed opens must dlclose immediately"
        );
        if key == "bad_table" {
            assert!(
                error.contains("Module did not return an exports table"),
                "{error}"
            );
        } else {
            assert!(
                error.contains(&format!("Native library failed to open: '{key}'")),
                "{error}"
            );
        }
        assert!(unsafe { (*state).module_cache.cached(key) }.is_none());
    }
    assert_eq!(eval_import(state, "broken"), FfiStatus::ErrModule);
    assert!(
        last_error(state).contains("Native library failed to open: 'broken'"),
        "{}",
        last_error(state)
    );
    assert_eq!(unsafe { (*state).native_libraries.len() }, 0);
    elara::elara_close(state);
    let _ = std::fs::remove_dir_all(&root);
}

static FINALIZER_RAN: AtomicBool = AtomicBool::new(false);
static FINALIZER_SAW_CLOSED: AtomicBool = AtomicBool::new(false);
static FINALIZER_MARKER: Mutex<Option<PathBuf>> = Mutex::new(None);

unsafe extern "C" fn marker_finalizer(_state: *mut ElaraState, _data: *mut c_void, _size: usize) {
    FINALIZER_RAN.store(true, Ordering::SeqCst);
    let closed = FINALIZER_MARKER
        .lock()
        .ok()
        .and_then(|guard| guard.clone())
        .is_some_and(|path| path.exists());
    FINALIZER_SAW_CLOSED.store(closed, Ordering::SeqCst);
}

pub fn native_so_handle_stays_open_until_after_gc_heap_free_on_close() {
    FINALIZER_RAN.store(false, Ordering::SeqCst);
    FINALIZER_SAW_CLOSED.store(false, Ordering::SeqCst);
    *FINALIZER_MARKER.lock().unwrap() = None;
    let root = std::env::temp_dir().join(format!("elara_native_so_order_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let library_dir = root.join("lib");
    std::fs::create_dir_all(&library_dir).unwrap();
    let marker = root.join("order.marker");

    let mut config = elara::elara_default_config();
    config.capabilities = ELARA_CAP_SAFE_DEFAULT | ELARA_CAP_NATIVE;
    let state = elara::elara_open_with_config(&config);
    assert!(!state.is_null());
    let table = elara::elara_new_table(state);
    assert!(elara::elara_is_table(state, table));
    elara::elara_gc_push_root(state, table);
    compile_shared_library(
        &library_dir,
        "ordered_so",
        &valid_library_source(&marker, table.0),
    );
    let directory = CString::new(library_dir.to_string_lossy().as_ref()).unwrap();
    assert_eq!(
        elara::elara_add_module_search_dir(state, directory.as_ptr()),
        FfiStatus::Ok
    );
    let desc = ElaraUserdataDesc {
        type_name: c"NativeSoOrder".as_ptr(),
        type_tag: 9,
        finalize: Some(marker_finalizer),
        trace: None,
    };
    let mut userdata = Value::NIL;
    let payload = elara::elara_new_userdata(state, 8, &desc, &mut userdata);
    assert!(!payload.is_null());
    elara::elara_gc_push_root(state, userdata);
    assert_eq!(
        eval_import(state, "ordered_so"),
        FfiStatus::Ok,
        "{}",
        last_error(state)
    );
    assert!(!marker.exists());
    assert_eq!(unsafe { (*state).native_libraries.len() }, 1);
    *FINALIZER_MARKER.lock().unwrap() = Some(marker.clone());
    elara::elara_close(state);
    assert!(FINALIZER_RAN.load(Ordering::SeqCst));
    assert!(
        !FINALIZER_SAW_CLOSED.load(Ordering::SeqCst),
        "GC finalizers must run before native libraries are dlclosed"
    );
    assert!(marker.exists(), "close must dlclose retained handles");
    *FINALIZER_MARKER.lock().unwrap() = None;
    let _ = std::fs::remove_dir_all(&root);
}
