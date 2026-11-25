pub mod diagnostics;
pub mod elarac;
pub mod options;
pub mod repl;
pub mod script;

use std::ffi::OsStr;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

fn run_binary(binary: &str, args: &[&OsStr], cwd: &Path) -> Output {
    Command::new(binary)
        .args(args)
        .current_dir(cwd)
        .env("ELARA_PATH", "")
        .env("ELARA_SYS_INI", "")
        .output()
        .expect("run binary")
}

pub fn run_raw(args: &[&OsStr], cwd: &Path) -> Output {
    run_binary(env!("CARGO_BIN_EXE_elara"), args, cwd)
}

pub fn run(args: &[&str], cwd: &Path) -> Output {
    let args: Vec<&OsStr> = args.iter().map(|arg| OsStr::new(*arg)).collect();
    run_raw(&args, cwd)
}

pub fn run_elarac(args: &[&str], cwd: &Path) -> Output {
    let args: Vec<&OsStr> = args.iter().map(|arg| OsStr::new(*arg)).collect();
    run_binary(env!("CARGO_BIN_EXE_elarac"), &args, cwd)
}

pub fn run_with_stdin(args: &[&str], cwd: &Path, input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_elara"))
        .args(args)
        .current_dir(cwd)
        .env("ELARA_PATH", "")
        .env("ELARA_SYS_INI", "")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn elara");
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(input.as_bytes()).expect("write stdin");
    }
    child.wait_with_output().expect("wait elara")
}

pub fn status_code(output: &Output) -> Option<i32> {
    output.status.code()
}
