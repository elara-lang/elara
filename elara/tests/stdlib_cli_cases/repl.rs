use std::path::Path;

use super::{run_with_stdin, status_code};

fn write_file(root: &Path, relative: &str, contents: &str) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

pub fn repl_evaluates_expressions_prints_values_handles_continuations_and_errors() {
    let root = std::env::temp_dir().join(format!("elara_cli_repl_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    write_file(&root, "lib/helper.ela", "export const H = 1\n");

    let input = "1 + 2\n\
                 \"hello\"\n\
                 [1, 2]\n\
                 1 +\n\
                 2\n\
                 (if true {\n\
                 3\n\
                 })\n\
                 missing_name\n\
                 1 + \"x\"\n\
                 4 + 5\n\
                 :help\n\
                 :quit\n";
    let output = run_with_stdin(&[], &root, input);
    assert_eq!(status_code(&output), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stdout.contains("elara> "), "{stdout}");
    assert!(stdout.contains("....> "), "{stdout}");
    assert!(stdout.contains("3\n"), "{stdout}");
    assert!(stdout.contains("hello\n"), "{stdout}");
    assert!(stdout.contains("<array>\n"), "{stdout}");
    assert!(stdout.contains("9\n"), "{stdout}");
    assert!(stdout.contains("REPL commands:"), "{stdout}");
    assert!(stdout.contains(":quit"), "{stdout}");
    assert!(stdout.contains(":help"), "{stdout}");
    assert!(
        stderr.contains("1:1: Undeclared identifier 'missing_name'"),
        "{stderr}"
    );
    assert!(
        stderr.contains("Attempt to perform '+' on int and string"),
        "{stderr}"
    );

    let output = run_with_stdin(&[], &root, "let x = 1\nx\n:quit\n");
    assert_eq!(status_code(&output), Some(0));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Undeclared identifier 'x'"),
        "top-level bindings must not persist: {stderr}"
    );

    let output = run_with_stdin(
        &["--lib", root.join("lib").to_str().unwrap()],
        &root,
        "import \"helper\" as h\n6 * 7\n:quit\n",
    );
    assert_eq!(status_code(&output), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stdout.contains("42\n"), "{stdout}");
    assert!(!stderr.contains("Module not found"), "{stderr}");

    let output = run_with_stdin(&["--sandbox"], &root, "1 + 1\n");
    assert_eq!(status_code(&output), Some(0));
    assert!(String::from_utf8_lossy(&output.stdout).contains("2\n"));
    let _ = std::fs::remove_dir_all(&root);
}
