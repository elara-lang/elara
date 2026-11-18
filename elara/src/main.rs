use core::ffi::CStr;
use std::ffi::CString;
use std::path::Path;
use std::process::ExitCode;

use elara::ffi::FfiStatus;
use elara::library::build_cli_search_path;
use elara::value::Value;
use elara::vm::{ELARA_CAP_CLI_DEFAULT, ELARA_CAP_SANDBOX};

const USAGE: &str = "usage: elara [options] [script.ela|script.elac] [args...]";

fn script_anchor(script: &str) -> String {
    match Path::new(script).parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_string_lossy().into_owned(),
        _ => ".".to_string(),
    }
}

fn last_error(state: *mut elara::ElaraState) -> String {
    let message = unsafe { CStr::from_ptr(elara::elara_last_error(state)) };
    message.to_string_lossy().into_owned()
}

fn execute_source(state: *mut elara::ElaraState, name: &str, source: &str) -> (FfiStatus, String) {
    let Ok(name_c) = CString::new(name) else {
        return (FfiStatus::ErrSyntax, "invalid module name".to_string());
    };
    let Ok(source_c) = CString::new(source) else {
        return (FfiStatus::ErrSyntax, "invalid source".to_string());
    };
    let mut result = Value::NIL;
    let status = elara::elara_eval(state, name_c.as_ptr(), source_c.as_ptr(), &mut result);
    (status, String::new())
}

fn execute_bytecode(state: *mut elara::ElaraState, bytes: &[u8]) -> FfiStatus {
    let mut closure = Value::NIL;
    let status = elara::elara_load_bytecode(state, bytes.as_ptr(), bytes.len(), &mut closure);
    if status != FfiStatus::Ok {
        return status;
    }
    let mut result = Value::NIL;
    elara::elara_call(state, closure, core::ptr::null(), 0, &mut result)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut index = 0;
    let mut options = true;
    let mut lib_flags = Vec::new();
    let mut eval_code: Option<String> = None;
    let mut sandbox = false;
    let mut script: Option<String> = None;
    while index < args.len() {
        let argument = &args[index];
        if options {
            match argument.as_str() {
                "--" => {
                    options = false;
                    index += 1;
                    continue;
                }
                "--help" | "-h" => {
                    println!("{USAGE}");
                    return ExitCode::SUCCESS;
                }
                "--version" | "-v" => {
                    println!("Elara {}", elara::VERSION);
                    return ExitCode::SUCCESS;
                }
                "--sandbox" => {
                    sandbox = true;
                    index += 1;
                    continue;
                }
                "--lib" => {
                    let Some(directory) = args.get(index + 1) else {
                        eprintln!("{USAGE}");
                        return ExitCode::from(2);
                    };
                    lib_flags.push(directory.clone());
                    index += 2;
                    continue;
                }
                "-e" => {
                    let Some(code) = args.get(index + 1) else {
                        eprintln!("{USAGE}");
                        return ExitCode::from(2);
                    };
                    eval_code = Some(code.clone());
                    index += 2;
                    continue;
                }
                _ if argument.starts_with('-') => {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                }
                _ => {
                    script = Some(argument.clone());
                    break;
                }
            }
        } else {
            script = Some(argument.clone());
            break;
        }
    }
    if eval_code.is_some() && script.is_some() {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    if eval_code.is_none() && script.is_none() {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }

    let anchor = match &script {
        Some(script) => script_anchor(script),
        None => ".".to_string(),
    };
    let env_path = std::env::var("ELARA_PATH").ok();
    let env_sys_ini = std::env::var("ELARA_SYS_INI").ok();
    let search_path = match build_cli_search_path(
        &anchor,
        &lib_flags,
        env_path.as_deref(),
        env_sys_ini.as_deref(),
    ) {
        Ok(search_path) => search_path,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(1);
        }
    };

    let mut config = elara::elara_default_config();
    config.capabilities = if sandbox {
        ELARA_CAP_SANDBOX
    } else {
        ELARA_CAP_CLI_DEFAULT
    };
    let state = elara::elara_open_with_config(&config);
    if state.is_null() {
        eprintln!("elara: failed to initialize state");
        return ExitCode::from(1);
    }
    let Ok(anchor_c) = CString::new(search_path.anchor.as_str()) else {
        eprintln!("elara: invalid entry anchor");
        elara::elara_close(state);
        return ExitCode::from(2);
    };
    elara::elara_set_module_anchor(state, anchor_c.as_ptr());
    for directory in &search_path.directories {
        let Ok(directory_c) = CString::new(directory.as_str()) else {
            eprintln!("elara: invalid module directory");
            elara::elara_close(state);
            return ExitCode::from(2);
        };
        if elara::elara_add_module_search_dir(state, directory_c.as_ptr()) != FfiStatus::Ok {
            eprintln!("elara: {}", last_error(state));
            elara::elara_close(state);
            return ExitCode::from(1);
        }
    }

    let (label, status) = if let Some(code) = eval_code {
        let (status, _) = execute_source(state, "-e", &code);
        ("-e".to_string(), status)
    } else {
        let script = script.expect("script or eval code is present");
        let bytes = match std::fs::read(&script) {
            Ok(bytes) => bytes,
            Err(error) => {
                eprintln!("elara: {script}: {error}");
                elara::elara_close(state);
                return ExitCode::from(2);
            }
        };
        let status = if script.ends_with(".elac") {
            execute_bytecode(state, &bytes)
        } else {
            let source = String::from_utf8_lossy(&bytes);
            let (status, _) = execute_source(state, &script, &source);
            status
        };
        (script, status)
    };
    let exit = if status == FfiStatus::Ok {
        ExitCode::SUCCESS
    } else {
        let message = last_error(state);
        if message.is_empty() {
            eprintln!("{label}: execution failed");
        } else {
            eprintln!("{label}: {message}");
        }
        ExitCode::from(1)
    };
    elara::elara_close(state);
    exit
}
