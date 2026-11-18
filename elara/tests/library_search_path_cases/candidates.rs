use core::ffi::CStr;
use core::ptr::null_mut;
use std::ffi::CString;
use std::path::Path;

use elara::ffi::{ElaraState, FfiStatus};
use elara::vm::{ELARA_CAP_NATIVE, ELARA_CAP_SAFE_DEFAULT, ELARA_CAP_SYS_ENV};

fn write_file(root: &Path, relative: &str, bytes: &[u8]) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, bytes).unwrap();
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

fn eval_import(state: *mut ElaraState, specifier: &str) -> FfiStatus {
    let name = CString::new("library_candidates").unwrap();
    let source = CString::new(format!("import \"{specifier}\" as m\n")).unwrap();
    let mut result = elara::value::Value::NIL;
    elara::elara_eval(state, name.as_ptr(), source.as_ptr(), &mut result)
}

fn last_error(state: *mut ElaraState) -> String {
    unsafe { CStr::from_ptr(elara::elara_last_error(state)) }
        .to_string_lossy()
        .into_owned()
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
    state
}

pub fn run() {
    let root = std::env::temp_dir().join(format!(
        "elara_library_candidates_disabled_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let setup = elara::elara_open();
    let bytecode = compile_bytecode(setup, "bc_only", "export const W = 2\n");
    elara::elara_close(setup);
    write_file(&root, "fs_only.ela", b"export const W = 1\n");
    write_file(&root, "bc_only.elac", &bytecode);
    write_file(&root, "so_only.so", b"not an ELF");
    write_file(&root, "order/init.ela", b"export const W = 3\n");
    write_file(&root, "order.so", b"not an ELF");
    let directory = CString::new(root.to_string_lossy().as_ref()).unwrap();

    let state = open_with_search_dir(&directory, ELARA_CAP_SAFE_DEFAULT);
    for key in ["fs_only", "bc_only", "so_only"] {
        assert_eq!(eval_import(state, key), FfiStatus::ErrModule, "{key}");
        let error = last_error(state);
        assert!(
            error.contains(&format!("Module not found: '{key}'")),
            "{key}: {error}"
        );
    }
    elara::elara_close(state);

    let state = open_with_search_dir(&directory, ELARA_CAP_SAFE_DEFAULT | ELARA_CAP_NATIVE);
    for key in ["fs_only", "bc_only"] {
        assert_eq!(eval_import(state, key), FfiStatus::ErrModule, "{key}");
        let error = last_error(state);
        assert!(
            error.contains(&format!("Module not found: '{key}'")),
            "{key}: {error}"
        );
    }
    elara::elara_close(state);

    let state = open_with_search_dir(&directory, ELARA_CAP_SAFE_DEFAULT | ELARA_CAP_SYS_ENV);
    for key in ["fs_only", "bc_only"] {
        assert_eq!(
            eval_import(state, key),
            FfiStatus::Ok,
            "{key}: {}",
            last_error(state)
        );
    }
    assert_eq!(eval_import(state, "so_only"), FfiStatus::ErrModule);
    let error = last_error(state);
    assert!(error.contains("Module not found: 'so_only'"), "{error}");
    elara::elara_close(state);

    let state = open_with_search_dir(
        &directory,
        ELARA_CAP_SAFE_DEFAULT | ELARA_CAP_SYS_ENV | ELARA_CAP_NATIVE,
    );
    assert_eq!(
        eval_import(state, "order"),
        FfiStatus::Ok,
        "{}",
        last_error(state)
    );
    elara::elara_close(state);
    let _ = std::fs::remove_dir_all(&root);
}
