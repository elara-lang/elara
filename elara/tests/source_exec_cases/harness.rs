use std::path::Path;
use std::process::{Command, Output};

use crate::common::{compile_to_bytes, last_source_error, run_bytes, run_source, with_temp_dir};
use elara::status::ElaraStatus;
use elara::value::Value;

#[derive(Debug)]
pub struct CliOutput {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

fn decode(output: Output) -> CliOutput {
    CliOutput {
        code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

fn elara_command() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_elara"));
    command.env("ELARA_PATH", "").env("ELARA_SYS_INI", "");
    command
}

pub fn run_cli_eval(source: &str) -> CliOutput {
    let output = elara_command()
        .args(["-e", source])
        .output()
        .expect("run elara -e");
    decode(output)
}

pub fn run_cli_file(source: &str) -> CliOutput {
    with_temp_dir(|directory| run_cli_path(directory, "main.ela", source, false))
}

pub fn run_cli_aot(source: &str) -> CliOutput {
    with_temp_dir(|directory| run_cli_path(directory, "main.ela", source, true))
}

fn run_cli_path(directory: &Path, name: &str, source: &str, aot: bool) -> CliOutput {
    let source_path = directory.join(name);
    std::fs::write(&source_path, source).expect("write source file");
    if aot {
        let bytecode_path = directory.join("main.elac");
        let compile = Command::new(env!("CARGO_BIN_EXE_elarac"))
            .arg("-o")
            .arg(&bytecode_path)
            .arg(&source_path)
            .current_dir(directory)
            .env("ELARA_PATH", "")
            .env("ELARA_SYS_INI", "")
            .output()
            .expect("run elarac");
        assert!(
            compile.status.success(),
            "elarac failed: {}",
            String::from_utf8_lossy(&compile.stderr)
        );
        let output = elara_command()
            .arg(&bytecode_path)
            .current_dir(directory)
            .output()
            .expect("run elara bytecode");
        return decode(output);
    }
    let output = elara_command()
        .arg(&source_path)
        .current_dir(directory)
        .output()
        .expect("run elara source file");
    decode(output)
}

pub fn assert_cli_ok(output: &CliOutput, stdout: &str) {
    assert_eq!(output.code, 0, "expected success, stderr={}", output.stderr);
    assert_eq!(output.stdout, stdout);
    assert!(
        output.stderr.is_empty(),
        "expected empty stderr, got {}",
        output.stderr
    );
}

pub fn assert_cli_fail(output: &CliOutput, stderr_needle: &str) {
    assert_ne!(output.code, 0, "expected failure, stdout={}", output.stdout);
    assert!(
        output.stderr.contains(stderr_needle),
        "stderr {:?} does not contain {stderr_needle:?}",
        output.stderr
    );
}

pub fn eval_ok(source: &str) -> Value {
    run_source(source).unwrap_or_else(|status| {
        panic!(
            "elara_eval failed for {source:?}: {status:?} {}",
            last_source_error()
        )
    })
}

pub fn eval_err(source: &str) -> (ElaraStatus, String) {
    let status = run_source(source).expect_err("expected elara_eval failure");
    (status, last_source_error())
}

pub fn eval_aot_ok(source: &str) -> Value {
    run_bytes(&compile_to_bytes(source)).unwrap_or_else(|status| {
        panic!(
            "AOT execution failed for {source:?}: {status:?} {}",
            last_source_error()
        )
    })
}
