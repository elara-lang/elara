use core::ffi::CStr;
use core::ptr::null_mut;
use std::ffi::CString;
use std::path::Path;

use elara::compiler::{
    MemoryModuleLoader, ModuleSpecifier, classify_module_specifier, compile_source_with_loader,
};
use elara::ffi::{ElaraState, FfiStatus};
use elara::status::ElaraStatus;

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
