use std::ffi::CString;
use std::path::Path;

use elara::ffi::FfiStatus;

use super::{run, status_code};

fn write_file(root: &Path, relative: &str, contents: &str) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, contents).unwrap();
}

fn compile_bytecode(name: &str, source: &str) -> Vec<u8> {
    let state = elara::elara_open();
    assert!(!state.is_null());
    let name = CString::new(name).unwrap();
    let source = CString::new(source).unwrap();
    let mut buffer: *mut u8 = std::ptr::null_mut();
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
    elara::elara_close(state);
    bytes
}

pub fn elara_cli_supports_eval_gas_mem_limit_sandbox_lib_disasm_and_version_help() {
    let root = std::env::temp_dir().join(format!("elara_cli_options_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    write_file(&root, "lib_one/helper_one.ela", "export const A = 1\n");
    write_file(&root, "lib_two/helper_two.ela", "export const B = 2\n");
    write_file(&root, "script.ela", "export const S = 1\n");
    write_file(&root, "-dash.ela", "export const D = 1\n");
    let script = root.join("script.ela");
    let bytecode_path = root.join("script.elac");
    std::fs::write(
        &bytecode_path,
        compile_bytecode("script.ela", "export const S = 1\n"),
    )
    .unwrap();

    for flag in ["--version", "-v"] {
        let output = run(&[flag], &root);
        assert!(output.status.success(), "{flag}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), "Elara 1.0.0\n");
    }

    for flag in ["--help", "-h"] {
        let output = run(&[flag], &root);
        assert!(output.status.success(), "{flag}");
        let help = String::from_utf8_lossy(&output.stdout);
        for expected in [
            "usage: elara",
            "-e <code>",
            "--gas <N>",
            "--mem-limit <N>",
            "--sandbox",
            "--lib <dir>",
            "--disasm",
            "--version",
            "--help",
        ] {
            assert!(help.contains(expected), "{flag} missing {expected}: {help}");
        }
    }

    let output = run(&["-e", "export const X = 1\n"], &root);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());

    let output = run(&["--disasm", "-e", "export const X = 1\n"], &root);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let disasm = String::from_utf8_lossy(&output.stdout);
    assert!(disasm.contains("-- module (-e) params="), "{disasm}");
    assert!(disasm.contains("max_stack="), "{disasm}");
    assert!(disasm.contains("upvals="), "{disasm}");
    assert!(disasm.contains("OP_NEWTABLE"), "{disasm}");
    assert!(
        disasm
            .lines()
            .any(|line| line.starts_with("0  ") || line.starts_with("1  ")),
        "{disasm}"
    );

    let output = run(&["--disasm", script.to_str().unwrap()], &root);
    assert!(output.status.success());
    let disasm = String::from_utf8_lossy(&output.stdout);
    assert!(
        disasm.contains(&format!("-- module ({}) params=", script.display())),
        "{disasm}"
    );
    let output = run(&["--disasm", bytecode_path.to_str().unwrap()], &root);
    assert!(output.status.success());
    let disasm = String::from_utf8_lossy(&output.stdout);
    assert!(disasm.contains("-- module ("), "{disasm}");
    assert!(disasm.contains("OP_NEWTABLE"), "{disasm}");

    let output = run(&["--", "-dash.ela"], &root);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let output = run(
        &[
            "--lib",
            root.join("lib_one").to_str().unwrap(),
            "--lib",
            root.join("lib_two").to_str().unwrap(),
            "-e",
            "import \"helper_one\" as one\nimport \"helper_two\" as two\n",
        ],
        &root,
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = run(
        &[
            "--sandbox",
            "--lib",
            root.join("lib_one").to_str().unwrap(),
            "-e",
            "import \"helper_one\" as one\n",
        ],
        &root,
    );
    assert_eq!(status_code(&output), Some(1));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("Module not found: 'helper_one'"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    for arguments in [
        vec!["--gas", "100", "-e", "export const X = 1\n"],
        vec!["--gas", "0", "-e", "export const X = 1\n"],
        vec!["--mem-limit", "1048576", "-e", "export const X = 1\n"],
        vec!["--mem-limit", "0", "-e", "export const X = 1\n"],
    ] {
        let output = run(&arguments, &root);
        assert!(
            output.status.success(),
            "{arguments:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let output = run(&["--mem-limit", "1", "-e", "export const X = 1\n"], &root);
    assert_eq!(status_code(&output), Some(1));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("Out of memory"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    for arguments in [
        vec!["-e", "export const X = 1\n", script.to_str().unwrap()],
        vec!["-e"],
        vec!["--gas"],
        vec!["--gas", "abc", "-e", "export const X = 1\n"],
        vec!["--gas", "-1", "-e", "export const X = 1\n"],
        vec![
            "--gas",
            "18446744073709551616",
            "-e",
            "export const X = 1\n",
        ],
        vec!["--mem-limit"],
        vec!["--mem-limit", "abc", "-e", "export const X = 1\n"],
        vec!["--lib"],
        vec!["--unknown"],
    ] {
        let output = run(&arguments, &root);
        assert_eq!(status_code(&output), Some(2), "{arguments:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("elara:"), "{arguments:?}: {stderr}");
        assert!(stderr.contains("usage: elara"), "{arguments:?}: {stderr}");
    }

    let output = run(
        &[
            "--gas",
            "100",
            "--mem-limit",
            "1048576",
            "--lib",
            root.join("lib_one").to_str().unwrap(),
            "-e",
            "import \"helper_one\" as one\n",
        ],
        &root,
    );
    assert!(output.status.success());

    let _ = std::fs::remove_dir_all(&root);
}
