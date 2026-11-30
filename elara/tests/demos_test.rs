use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("repository root")
        .to_path_buf()
}

fn demo_files() -> Vec<PathBuf> {
    let demos = repo_root().join("demos");
    let mut files = Vec::new();
    for entry in fs::read_dir(&demos).expect("read demos directory") {
        let path = entry.expect("demo entry").path();
        let name = path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or_default();
        let bytes = name.as_bytes();
        if name.ends_with(".ela")
            && bytes.len() >= 4
            && bytes[0] == b'0'
            && (b'1'..=b'8').contains(&bytes[1])
            && bytes[2] == b'_'
        {
            files.push(path);
        }
    }
    files.sort();
    files
}

fn temp_directory(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("elara_{name}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).expect("create temp directory");
    path
}

#[test]
fn all_ela_demos_execute_identically_from_source_and_aot_bytecode() {
    let demos = repo_root().join("demos");
    let files = demo_files();
    assert!(!files.is_empty(), "no demo files found");
    let temp = temp_directory("demos_parity");
    for file in &files {
        let name = file.file_stem().unwrap().to_str().unwrap();
        let source_output = Command::new(env!("CARGO_BIN_EXE_elara"))
            .arg("--lib")
            .arg(&demos)
            .arg(file)
            .output()
            .expect("run elara on source demo");
        assert!(
            source_output.status.success(),
            "source demo {name} failed: {}",
            String::from_utf8_lossy(&source_output.stderr)
        );
        assert!(
            !source_output.stdout.is_empty(),
            "source demo {name} produced no stdout"
        );
        let elac_path = temp.join(format!("{name}.elac"));
        let compile_output = Command::new(env!("CARGO_BIN_EXE_elarac"))
            .arg("-o")
            .arg(&elac_path)
            .arg(file)
            .output()
            .expect("compile demo");
        assert!(
            compile_output.status.success(),
            "compiling demo {name} failed: {}",
            String::from_utf8_lossy(&compile_output.stderr)
        );
        assert!(elac_path.is_file(), "missing bytecode for {name}");
        let bytecode_output = Command::new(env!("CARGO_BIN_EXE_elara"))
            .arg("--lib")
            .arg(&demos)
            .arg(&elac_path)
            .output()
            .expect("run elara on bytecode demo");
        assert!(
            bytecode_output.status.success(),
            "bytecode demo {name} failed: {}",
            String::from_utf8_lossy(&bytecode_output.stderr)
        );
        assert_eq!(
            source_output.stdout, bytecode_output.stdout,
            "stdout mismatch between source and .elac for {name}"
        );
        assert_eq!(
            source_output.stderr, bytecode_output.stderr,
            "stderr mismatch between source and .elac for {name}"
        );
    }
    let _ = fs::remove_dir_all(&temp);
}
