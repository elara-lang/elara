pub mod diagnostics;
pub mod options;

use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, Output};

pub fn run_raw(args: &[&OsStr], cwd: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_elara"))
        .args(args)
        .current_dir(cwd)
        .env("ELARA_PATH", "")
        .env("ELARA_SYS_INI", "")
        .output()
        .expect("run elara")
}

pub fn run(args: &[&str], cwd: &Path) -> Output {
    let args: Vec<&OsStr> = args.iter().map(|arg| OsStr::new(*arg)).collect();
    run_raw(&args, cwd)
}

pub fn status_code(output: &Output) -> Option<i32> {
    output.status.code()
}
