use core::ffi::{CStr, c_char, c_void};
use core::ptr::null_mut;
use std::ffi::CString;
use std::path::Path;
use std::sync::Mutex;

use elara::compiler::{
    LoadFrame, MemoryModuleLoader, ModuleSpecifier, classify_module_specifier,
    compile_source_with_loader, resolve_relative_specifier,
};
use elara::ffi::{ElaraState, FfiStatus};
use elara::status::ElaraStatus;

mod library_search_path_cases;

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

fn eval_import(state: *mut ElaraState, specifier: &str) -> FfiStatus {
    let name = CString::new("library_test").unwrap();
    let source = CString::new(format!("import \"{specifier}\" as m\n")).unwrap();
    let mut result = elara::value::Value::NIL;
    elara::elara_eval(state, name.as_ptr(), source.as_ptr(), &mut result)
}

fn last_error(state: *mut ElaraState) -> String {
    unsafe { CStr::from_ptr(elara::elara_last_error(state)) }
        .to_string_lossy()
        .into_owned()
}

fn write_file(root: &Path, relative: &str, bytes: &[u8]) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, bytes).unwrap();
}

#[test]
fn library_logical_name_prefers_elac_then_ela_then_init_and_strips_suffix_once() {
    let root =
        std::env::temp_dir().join(format!("elara_library_candidates_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    let state = elara::elara_open();
    assert!(!state.is_null());
    let valid_bytecode = compile_bytecode(state, "candidate", "export const V = 1\n");
    write_file(&root, "a/b.elac", &valid_bytecode);
    write_file(&root, "a/b.ela", b"@@ invalid source\n");
    write_file(&root, "c/d.ela", b"export const V = 2\n");
    write_file(&root, "c/d/init.elac", b"not bytecode");
    write_file(&root, "e/f/init.elac", &valid_bytecode);
    write_file(&root, "e/f/init.ela", b"@@ invalid source\n");
    write_file(&root, "g/h/init.ela", b"export const V = 4\n");
    write_file(&root, "vec/geom.ela.ela", b"export const V = 5\n");
    write_file(&root, "bin/mod.elac.elac", &valid_bytecode);

    let search_dir = CString::new(root.to_string_lossy().as_ref()).unwrap();
    assert_eq!(
        elara::elara_add_module_search_dir(state, search_dir.as_ptr()),
        FfiStatus::Ok
    );
    for specifier in [
        "a/b",
        "c/d",
        "e/f",
        "g/h",
        "vec/geom.ela.ela",
        "bin/mod.elac.elac",
    ] {
        assert_eq!(
            eval_import(state, specifier),
            FfiStatus::Ok,
            "{specifier}: {}",
            last_error(state)
        );
    }
    elara::elara_close(state);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn library_relative_import_rejects_escape_and_absolute_specifier() {
    for (specifier, expected) in [
        ("", "Module path traversal rejected"),
        ("a\\b", "Module path traversal rejected"),
        (".", "Module path traversal rejected"),
        ("..", "Module path traversal rejected"),
        ("a/../b", "Module path traversal rejected"),
        ("a/./b", "Module path traversal rejected"),
        ("/absolute", "Module path is absolute: '/absolute'"),
        ("a\0b", "Invalid module specifier"),
    ] {
        let error = classify_module_specifier(specifier).expect_err("invalid specifier");
        assert_eq!(error.status, ElaraStatus::ErrModule, "{specifier:?}");
        assert_eq!(error.message, expected, "{specifier:?}");
    }
    assert_eq!(
        classify_module_specifier("a/b.ela").unwrap(),
        ModuleSpecifier::Logical("a/b".to_string())
    );
    assert_eq!(
        classify_module_specifier("a/b.elac").unwrap(),
        ModuleSpecifier::Logical("a/b".to_string())
    );
    assert_eq!(
        classify_module_specifier("x.ela.ela").unwrap(),
        ModuleSpecifier::Logical("x.ela".to_string())
    );
    assert_eq!(
        classify_module_specifier("dir.ela/file").unwrap(),
        ModuleSpecifier::Logical("dir.ela/file".to_string())
    );
    assert_eq!(
        classify_module_specifier("./dep").unwrap(),
        ModuleSpecifier::Relative("./dep".to_string())
    );
    assert_eq!(
        classify_module_specifier("../up").unwrap(),
        ModuleSpecifier::Relative("../up".to_string())
    );
    assert_eq!(
        classify_module_specifier("./a//b").unwrap_err().message,
        "Module path traversal rejected"
    );

    let mut loader = MemoryModuleLoader::new();
    for (specifier, expected) in [
        ("a/../escape", "Module path traversal rejected"),
        ("/absolute", "Module path is absolute: '/absolute'"),
    ] {
        let source = format!("import \"{specifier}\" as m\n");
        let error =
            compile_source_with_loader(&source, &mut loader).expect_err("invalid import specifier");
        assert_eq!(error.status, ElaraStatus::ErrModule);
        assert_eq!(error.message, expected, "{specifier}");
    }
    let error = compile_source_with_loader("import \"../escape\" as m\n", &mut loader)
        .expect_err("relative import without anchor");
    assert_eq!(error.status, ElaraStatus::ErrModule);
    assert_eq!(error.message, "Relative import requires a file anchor");

    let state = elara::elara_open();
    assert!(!state.is_null());
    assert_eq!(eval_import(state, "a/../escape"), FfiStatus::ErrModule);
    assert!(last_error(state).contains("Module path traversal rejected"));
    assert_eq!(eval_import(state, "/absolute"), FfiStatus::ErrModule);
    assert!(last_error(state).contains("Module path is absolute: '/absolute'"));
    elara::elara_close(state);
}

static RELATIVE_LOADER_KEYS: Mutex<Vec<String>> = Mutex::new(Vec::new());

unsafe extern "C" fn relative_host_loader(
    _state: *mut ElaraState,
    specifier: *const c_char,
    out_bytes: *mut *const u8,
    out_len: *mut usize,
    out_is_bytecode: *mut bool,
    _ud: *mut c_void,
) -> FfiStatus {
    // SAFETY: The runtime passes a valid normalized specifier.
    let specifier = unsafe { CStr::from_ptr(specifier) }
        .to_string_lossy()
        .into_owned();
    if let Ok(mut keys) = RELATIVE_LOADER_KEYS.lock() {
        keys.push(specifier.clone());
    }
    let source: &[u8] = match specifier.as_str() {
        "host/main" => b"import \"./helper\" as h\nexport const M = 1\n",
        "host/helper" => b"export const H = 1\n",
        _ => &[],
    };
    // SAFETY: The output pointers are valid for this callback.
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

#[test]
fn library_relative_import_uses_same_cache_key_as_logical_name_and_rejects_escapes() {
    let frame = LoadFrame::new("/root", "vec/sub");
    assert_eq!(
        resolve_relative_specifier(&frame, "./helper").unwrap(),
        "vec/sub/helper"
    );
    assert_eq!(
        resolve_relative_specifier(&frame, "../geom.ela").unwrap(),
        "vec/geom"
    );
    let error = resolve_relative_specifier(&frame, "../../../outside").unwrap_err();
    assert_eq!(error.status, ElaraStatus::ErrModule);
    assert_eq!(
        error.message,
        "Module path traversal rejected: '../../../outside'"
    );
    assert_eq!(
        resolve_relative_specifier(&LoadFrame::entry("/root"), "./dep").unwrap(),
        "dep"
    );

    let root = std::env::temp_dir().join(format!("elara_library_relative_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    write_file(&root, "entrydep.ela", b"export const E = 6\n");
    write_file(&root, "vec/geom.ela", b"export const G = 1\n");
    write_file(&root, "vec/helper.ela", b"export const H = 3\n");
    write_file(
        &root,
        "vec/main.ela",
        b"import \"./helper\" as h\nexport const M = 2\n",
    );
    write_file(
        &root,
        "vec/sub/main.ela",
        b"import \"../geom\" as g\nexport const S = 2\n",
    );
    write_file(
        &root,
        "vec/sub/escape.ela",
        b"import \"../../../outside\" as m\n",
    );
    write_file(
        &root,
        "pkg2/init.ela",
        b"import \"./helper\" as h\nexport const P = 4\n",
    );
    write_file(&root, "pkg2/helper.ela", b"export const H = 5\n");

    let state = elara::elara_open();
    assert!(!state.is_null());
    let root_c = CString::new(root.to_string_lossy().as_ref()).unwrap();
    elara::elara_set_module_anchor(state, root_c.as_ptr());
    assert_eq!(
        elara::elara_add_module_search_dir(state, root_c.as_ptr()),
        FfiStatus::Ok
    );

    assert_eq!(
        eval_import(state, "./entrydep"),
        FfiStatus::Ok,
        "{}",
        last_error(state)
    );
    assert_eq!(
        eval_import(state, "vec/main"),
        FfiStatus::Ok,
        "{}",
        last_error(state)
    );
    // SAFETY: `state` was returned by `elara_open` and remains open.
    assert!(unsafe { (*state).module_cache.cached("vec/helper") }.is_some());
    assert_eq!(
        eval_import(state, "vec/sub/main"),
        FfiStatus::Ok,
        "{}",
        last_error(state)
    );
    // SAFETY: `state` was returned by `elara_open` and remains open.
    assert!(unsafe { (*state).module_cache.cached("vec/geom") }.is_some());
    assert_eq!(
        eval_import(state, "vec/geom"),
        FfiStatus::Ok,
        "{}",
        last_error(state)
    );
    assert_eq!(
        eval_import(state, "pkg2"),
        FfiStatus::Ok,
        "{}",
        last_error(state)
    );

    assert_eq!(eval_import(state, "vec/sub/escape"), FfiStatus::ErrModule);
    let error = last_error(state);
    assert!(
        error.contains("Module path traversal rejected: '../../../outside'"),
        "{error}"
    );

    if let Ok(mut keys) = RELATIVE_LOADER_KEYS.lock() {
        keys.clear();
    }
    elara::elara_set_module_loader(state, Some(relative_host_loader), null_mut());
    assert_eq!(
        eval_import(state, "host/main"),
        FfiStatus::Ok,
        "{}",
        last_error(state)
    );
    let keys = RELATIVE_LOADER_KEYS.lock().unwrap().clone();
    assert!(keys.iter().any(|key| key == "host/main"), "{keys:?}");
    assert!(keys.iter().any(|key| key == "host/helper"), "{keys:?}");
    elara::elara_close(state);

    let state = elara::elara_open();
    assert!(!state.is_null());
    let search_dir = CString::new(root.to_string_lossy().as_ref()).unwrap();
    assert_eq!(
        elara::elara_add_module_search_dir(state, search_dir.as_ptr()),
        FfiStatus::Ok
    );
    assert_eq!(eval_import(state, "./entrydep"), FfiStatus::ErrModule);
    assert!(last_error(state).contains("Relative import requires a file anchor"));
    elara::elara_close(state);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn library_search_path_order_is_script_then_lib_flag_then_local_ini_then_env_then_system_ini() {
    library_search_path_cases::search_order::run();
}

#[test]
fn disabled_filesystem_and_so_candidates_are_skipped_as_not_found() {
    library_search_path_cases::candidates::run();
}

#[test]
fn library_relative_lib_path_resolves_against_the_ini_directory() {
    library_search_path_cases::ini::relative_lib_path_resolves_against_the_ini_directory();
}

#[test]
fn library_ini_syntax_error_stops_the_cli_before_the_script() {
    library_search_path_cases::ini::ini_syntax_error_stops_the_cli_before_the_script();
}
