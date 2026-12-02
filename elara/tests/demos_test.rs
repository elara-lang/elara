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

fn ensure_release_artifacts() {
    let root = repo_root();
    let required = [
        root.join("target/release/elara"),
        root.join("target/release/libelara.a"),
    ];
    if required.iter().all(|path| path.is_file()) {
        return;
    }
    let output = Command::new("make")
        .arg("build-linux")
        .current_dir(&root)
        .output()
        .expect("run make build-linux");
    assert!(
        output.status.success(),
        "make build-linux failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn c_ffi_demo_compiles_and_passes_host_assertions() {
    ensure_release_artifacts();
    let root = repo_root();
    let temp = temp_directory("c_ffi_demo");
    let binary = temp.join("elara_ffi_demo");
    let compiler = std::env::var("CC").unwrap_or_else(|_| "cc".to_string());
    let output = Command::new(&compiler)
        .args(["-std=c99", "-Wall", "-Wextra", "-Werror", "-I"])
        .arg(root.join("elara/include"))
        .arg(root.join("demos/09_c_ffi_sandbox_host.c"))
        .arg(root.join("target/release/libelara.a"))
        .args(["-lm", "-lpthread", "-ldl", "-o"])
        .arg(&binary)
        .output()
        .expect("compile C FFI demo");
    assert!(
        output.status.success(),
        "C FFI demo build failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let run = Command::new(&binary).output().expect("run C FFI demo");
    assert!(
        run.status.success(),
        "C FFI demo failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(
        String::from_utf8_lossy(&run.stdout).contains("C99 FFI host demo passed"),
        "{}",
        String::from_utf8_lossy(&run.stdout)
    );
    let _ = fs::remove_dir_all(&temp);
}

#[test]
fn native_library_demo_loads_with_lib_and_is_hidden_under_sandbox() {
    ensure_release_artifacts();
    let root = repo_root();
    let temp = temp_directory("native_demo");
    let native_dir = temp.join("elara_native");
    fs::create_dir_all(&native_dir).expect("create native demo dir");
    let library_path = native_dir.join("native_demo.so");
    let compiler = std::env::var("CC").unwrap_or_else(|_| "cc".to_string());
    let output = Command::new(&compiler)
        .args(["-shared", "-fPIC", "-I"])
        .arg(root.join("elara/include"))
        .arg(root.join("demos/10_native_library.c"))
        .arg("-o")
        .arg(&library_path)
        .output()
        .expect("compile native demo library");
    assert!(
        output.status.success(),
        "native demo build failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let elara = root.join("target/release/elara");
    let script = root.join("demos/10_native_library.ela");
    let run = Command::new(&elara)
        .arg("--lib")
        .arg(&native_dir)
        .arg(&script)
        .output()
        .expect("run native demo");
    assert!(
        run.status.success(),
        "native demo failed:\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(
        String::from_utf8_lossy(&run.stdout).contains("native value=42 message=hello, Elara"),
        "{}",
        String::from_utf8_lossy(&run.stdout)
    );
    let sandboxed = Command::new(&elara)
        .arg("--sandbox")
        .arg("--lib")
        .arg(&native_dir)
        .arg(&script)
        .output()
        .expect("run sandboxed native demo");
    assert!(!sandboxed.status.success(), "sandbox must hide native_demo");
    assert!(
        String::from_utf8_lossy(&sandboxed.stderr).contains("Module not found: 'native_demo'"),
        "{}",
        String::from_utf8_lossy(&sandboxed.stderr)
    );
    let _ = fs::remove_dir_all(&temp);
}

#[test]
fn run_demos_script_succeeds_and_prints_exact_success_line() {
    ensure_release_artifacts();
    let root = repo_root();
    let script = root.join("demos/run_demos.sh");
    let output = Command::new(&script)
        .current_dir(&root)
        .output()
        .expect("run demo script");
    assert!(
        output.status.success(),
        "demo script failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "All 10 Elara demos passed (source + AOT .elac + C99 FFI + native library)\n"
    );
}
