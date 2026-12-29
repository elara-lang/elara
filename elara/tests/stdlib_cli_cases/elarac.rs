use std::path::Path;

use elara::compiler::bytecode::{BytecodeHeader, HEADER_SIZE};
use elara::ffi::FfiStatus;
use elara::value::Value;
use elara::vm::ObjClosure;

use super::{run, run_elarac, status_code};

fn write_file(root: &Path, relative: &str, contents: &str) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

pub fn elarac_strip_and_check_flags_produce_stripped_valid_bytecode() {
    let root = std::env::temp_dir().join(format!("elara_cli_elarac_flags_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    write_file(&root, "main.ela", "export fn f() { return 7 }\n");
    write_file(&root, "check.ela", "export const C = 1\n");
    write_file(&root, "bad.ela", "return 1\n");

    let output = run_elarac(&["--check", "check.ela"], &root);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    assert!(!root.join("check.elac").exists());
    let output = run_elarac(&["--check", "-o", "ignored.elac", "check.ela"], &root);
    assert!(output.status.success());
    assert!(!root.join("ignored.elac").exists());
    let output = run_elarac(&["--strip", "--check", "main.ela"], &root);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!root.join("main.elac").exists());

    let output = run_elarac(&["--strip", "-o", "stripped.elac", "main.ela"], &root);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let bytes = std::fs::read(root.join("stripped.elac")).unwrap();
    let header = BytecodeHeader::decode(&bytes[..HEADER_SIZE]).expect("header");
    assert!(header.is_stripped());

    let state = elara::elara_open();
    assert!(!state.is_null());
    let mut closure = Value::NIL;
    assert_eq!(
        elara::elara_load_bytecode(state, bytes.as_ptr(), bytes.len(), &mut closure),
        FfiStatus::Ok
    );
    // SAFETY: `closure` was loaded as a closure value.
    let closure_ref = unsafe { &*closure.as_obj().cast::<ObjClosure>() };
    // SAFETY: The closure owns a live prototype tree.
    let proto = unsafe { &*closure_ref.proto };
    assert!(proto.source_name.is_null());
    assert!(proto.name.is_null());
    assert_eq!(proto.line_run_count, 0);
    assert!(proto.line_runs.is_null());
    assert!(proto.proto_count >= 1);
    // SAFETY: `protos` owns `proto_count` child pointers.
    let child = unsafe { &**proto.protos };
    assert!(child.source_name.is_null());
    assert!(child.name.is_null());
    assert_eq!(child.line_run_count, 0);
    assert!(child.line_runs.is_null());
    assert!(child.code_count > 0);
    elara::elara_close(state);
    assert!(run(&["stripped.elac"], &root).status.success());

    let elarac_disasm = run_elarac(&["--disasm", "-o", "disasm.elac", "main.ela"], &root);
    let elara_disasm = run(&["--disasm", "main.ela"], &root);
    assert!(elarac_disasm.status.success());
    assert!(elara_disasm.status.success());
    assert_eq!(elarac_disasm.stdout, elara_disasm.stdout);
    let disasm = String::from_utf8_lossy(&elarac_disasm.stdout);
    assert!(disasm.contains("-- module (main.ela) params="), "{disasm}");
    assert!(disasm.contains("OP_NEWTABLE"), "{disasm}");
    assert!(root.join("disasm.elac").exists());

    let checked_disasm = run_elarac(&["--disasm", "--check", "check.ela"], &root);
    assert!(checked_disasm.status.success());
    assert!(
        String::from_utf8_lossy(&checked_disasm.stdout).contains("-- module (check.ela) params=")
    );
    assert!(!root.join("check.elac").exists());

    let output = run_elarac(&["bad.ela"], &root);
    assert_eq!(status_code(&output), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.starts_with("bad.ela:"), "{stderr}");
    assert!(stderr.contains("return outside function"), "{stderr}");
    assert!(!root.join("bad.elac").exists());

    let output = run_elarac(&["--unknown"], &root);
    assert_eq!(status_code(&output), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("elarac:"), "{stderr}");
    assert!(stderr.contains("usage: elarac"), "{stderr}");

    let output = run_elarac(&["missing.ela"], &root);
    assert_eq!(status_code(&output), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("elarac:"), "{stderr}");
    assert!(stderr.contains("missing.ela"), "{stderr}");
    let _ = std::fs::remove_dir_all(&root);
}
