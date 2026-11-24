pub mod diagnostics;
pub mod options;
pub mod script;

use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, Output};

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

pub fn status_code(output: &Output) -> Option<i32> {
    output.status.code()
}
