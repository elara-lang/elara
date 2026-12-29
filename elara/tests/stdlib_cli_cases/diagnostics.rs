use std::path::Path;

use super::{run, status_code};

fn write_file(root: &Path, relative: &str, contents: &[u8]) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

pub fn cli_diagnostics_and_exit_codes_match_spec_for_compile_runtime_and_usage_errors() {
    let root = std::env::temp_dir().join(format!("elara_cli_diagnostics_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    write_file(&root, "compile_error.ela", b"return 1\n");
    let compile_script = root.join("compile_error.ela");
    let output = run(&[compile_script.to_str().unwrap()], &root);
    assert_eq!(status_code(&output), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.starts_with(&format!("{}:", compile_script.display())),
        "{stderr}"
    );
    assert!(stderr.contains("return outside function"), "{stderr}");
    assert!(stderr.contains(":1:") || stderr.contains(":2:"), "{stderr}");

    write_file(
        &root,
        "missing_import.ela",
        b"import \"missing_mod\" as m\n",
    );
    let missing_script = root.join("missing_import.ela");
    let output = run(&[missing_script.to_str().unwrap()], &root);
    assert_eq!(status_code(&output), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Module not found: 'missing_mod'"),
        "{stderr}"
    );
    assert!(
        stderr.contains(&compile_script_label(&missing_script)),
        "{stderr}"
    );

    write_file(&root, "bad.so", b"not an ELF");
    write_file(&root, "runtime_error.ela", b"import \"bad\" as bad\n");
    let runtime_script = root.join("runtime_error.ela");
    let output = run(&[runtime_script.to_str().unwrap()], &root);
    assert_eq!(status_code(&output), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Native library failed to open: 'bad'"),
        "{stderr}"
    );
    assert!(
        stderr.contains(&runtime_script.to_string_lossy().into_owned()),
        "{stderr}"
    );
    assert!(stderr.contains("  at "), "{stderr}");

    write_file(&root, "broken.elac", b"not bytecode");
    let broken_script = root.join("broken.elac");
    let output = run(&[broken_script.to_str().unwrap()], &root);
    assert_eq!(status_code(&output), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.starts_with(&format!("{}:", broken_script.display())),
        "{stderr}"
    );

    let output = run(&["--unknown-option"], &root);
    assert_eq!(status_code(&output), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("elara:"), "{stderr}");
    assert!(stderr.contains("usage: elara"), "{stderr}");

    let output = run(&["missing-script.ela"], &root);
    assert_eq!(status_code(&output), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("elara:"), "{stderr}");
    assert!(stderr.contains("missing-script.ela"), "{stderr}");
    let _ = std::fs::remove_dir_all(&root);
}

fn compile_script_label(path: &Path) -> String {
    format!("{}:", path.display())
}
