use core::ffi::CStr;
use std::ffi::CString;
use std::path::Path;
use std::process::ExitCode;

use elara::ffi::FfiStatus;
use elara::value::Value;
use elara::vm::ELARA_CAP_ALL;

const USAGE: &str =
    "usage: elarac [-o <out.elac>] [--strip] [--check] [--disasm] [--lib <dir>]... <input.ela>";

fn usage_error(message: &str) -> ExitCode {
    eprintln!("elarac: {message}");
    eprintln!("{USAGE}");
    ExitCode::from(2)
}

fn last_error(state: *mut elara::ElaraState) -> String {
    // SAFETY: `state` is a live state pointer.
    unsafe { CStr::from_ptr(elara::elara_last_error(state)) }
        .to_string_lossy()
        .into_owned()
}

fn has_location_prefix(message: &str) -> bool {
    let mut parts = message.splitn(3, ':');
    let Some(line) = parts.next() else {
        return false;
    };
    let Some(column) = parts.next() else {
        return false;
    };
    parts.next().is_some()
        && !line.is_empty()
        && !column.is_empty()
        && line.bytes().all(|byte| byte.is_ascii_digit())
        && column.bytes().all(|byte| byte.is_ascii_digit())
}

fn report_failure(input: &str, message: &str) -> ExitCode {
    let message = if message.is_empty() {
        "compilation failed"
    } else {
        message
    };
    if has_location_prefix(message) {
        eprintln!("{input}:{message}");
    } else {
        eprintln!("{input}: {message}");
    }
    ExitCode::from(1)
}

fn script_anchor(input: &str) -> String {
    match Path::new(input).parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_string_lossy().into_owned(),
        _ => ".".to_string(),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut index = 0;
    let mut options = true;
    let mut output: Option<String> = None;
    let mut lib_flags = Vec::new();
    let mut input: Option<String> = None;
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
                "-o" => {
                    let Some(value) = args.get(index + 1) else {
                        return usage_error("missing argument for -o");
                    };
                    if value.is_empty() {
                        return usage_error("empty output path for -o");
                    }
                    output = Some(value.clone());
                    index += 2;
                    continue;
                }
                "--lib" => {
                    let Some(directory) = args.get(index + 1) else {
                        return usage_error("missing argument for --lib");
                    };
                    if directory.is_empty() {
                        return usage_error("empty directory for --lib");
                    }
                    lib_flags.push(directory.clone());
                    index += 2;
                    continue;
                }
                _ if argument.starts_with('-') => {
                    return usage_error(&format!("unknown option '{argument}'"));
                }
                _ => {
                    input = Some(argument.clone());
                    index += 1;
                    break;
                }
            }
        } else {
            input = Some(argument.clone());
            index += 1;
            break;
        }
    }
    if index < args.len() {
        return usage_error(&format!("unexpected argument '{}'", args[index]));
    }
    let Some(input) = input else {
        return usage_error("no input file provided");
    };
    let source = match std::fs::read(&input) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(_) => {
                eprintln!("elarac: {input}: invalid UTF-8 source");
                return ExitCode::from(2);
            }
        },
        Err(error) => {
            eprintln!("elarac: {input}: {error}");
            return ExitCode::from(2);
        }
    };

    let anchor = script_anchor(&input);
    let mut directories = vec![anchor.clone()];
    if !directories.iter().any(|directory| directory == ".") {
        directories.push(".".to_string());
    }
    directories.extend(lib_flags.iter().cloned());

    let mut config = elara::elara_default_config();
    config.capabilities = ELARA_CAP_ALL;
    let state = elara::elara_open_with_config(&config);
    if state.is_null() {
        eprintln!("elarac: Out of memory");
        return ExitCode::from(1);
    }
    let Ok(anchor_c) = CString::new(anchor.as_str()) else {
        eprintln!("elarac: invalid entry anchor");
        elara::elara_close(state);
        return ExitCode::from(2);
    };
    elara::elara_set_module_anchor(state, anchor_c.as_ptr());
    for directory in &directories {
        let Ok(directory_c) = CString::new(directory.as_str()) else {
            eprintln!("elarac: invalid module directory");
            elara::elara_close(state);
            return ExitCode::from(2);
        };
        if elara::elara_add_module_search_dir(state, directory_c.as_ptr()) != FfiStatus::Ok {
            eprintln!("elarac: {}", last_error(state));
            elara::elara_close(state);
            return ExitCode::from(1);
        }
    }

    let Ok(name_c) = CString::new(input.as_str()) else {
        eprintln!("elarac: {input}: invalid input path");
        elara::elara_close(state);
        return ExitCode::from(2);
    };
    let Ok(source_c) = CString::new(source.as_str()) else {
        eprintln!("elarac: {input}: source contains NUL");
        elara::elara_close(state);
        return ExitCode::from(2);
    };
    let mut buffer: *mut u8 = core::ptr::null_mut();
    let mut length = 0usize;
    let status = elara::elara_compile_to_bytecode(
        state,
        name_c.as_ptr(),
        source_c.as_ptr(),
        &mut buffer,
        &mut length,
    );
    if status != FfiStatus::Ok {
        let message = last_error(state);
        elara::elara_close(state);
        return report_failure(&input, &message);
    }
    let bytes = if buffer.is_null() || length == 0 {
        Vec::new()
    } else {
        // SAFETY: The compiler returned a readable buffer of `length` bytes.
        unsafe { core::slice::from_raw_parts(buffer, length) }.to_vec()
    };
    elara::elara_free_buffer(state, buffer, length);

    let mut closure = Value::NIL;
    let verify_status =
        elara::elara_load_bytecode(state, bytes.as_ptr(), bytes.len(), &mut closure);
    if verify_status != FfiStatus::Ok {
        let message = last_error(state);
        elara::elara_close(state);
        return report_failure(&input, &message);
    }

    let output_path = output.unwrap_or_else(|| {
        if let Some(stem) = input.strip_suffix(".ela") {
            format!("{stem}.elac")
        } else {
            format!("{input}.elac")
        }
    });
    if let Err(error) = std::fs::write(&output_path, &bytes) {
        eprintln!("elarac: {output_path}: {error}");
        elara::elara_close(state);
        return ExitCode::from(2);
    }
    elara::elara_close(state);
    ExitCode::SUCCESS
}
