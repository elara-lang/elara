use core::ffi::{CStr, c_char};
use core::ptr::{null, null_mut};
use std::ffi::CString;
use std::path::Path;
use std::process::ExitCode;

use elara::compiler::{LoadFrame, ObjProto, disassemble_instruction};
use elara::ffi::FfiStatus;
use elara::library::build_cli_search_path;
use elara::value::{ObjString, ObjType, Value};
use elara::vm::{ELARA_CAP_CLI_DEFAULT, ELARA_CAP_SANDBOX, ObjClosure};

const USAGE: &str = "usage: elara [options] [script.ela|script.elac] [args...]\n\
options:\n\
  -e <code>           evaluate inline module code and exit\n\
  --gas <N>           set instruction gas limit\n\
  --mem-limit <N>     set heap memory limit in bytes\n\
  --sandbox           disable SYS_ENV and NATIVE capabilities\n\
  --lib <dir>         add a module search directory (repeatable)\n\
  --disasm            print module disassembly before execution\n\
  --version, -v       print version and exit\n\
  --help, -h          print help and exit";

#[derive(Default)]
struct CliOptions {
    eval_code: Option<String>,
    gas_limit: Option<u64>,
    mem_limit: Option<usize>,
    sandbox: bool,
    lib_flags: Vec<String>,
    disasm: bool,
    script: Option<String>,
}

fn usage_error(message: &str) -> ExitCode {
    eprintln!("elara: {message}");
    eprintln!("{USAGE}");
    ExitCode::from(2)
}

fn parse_decimal_u64(option: &str, value: &str) -> Result<u64, ExitCode> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(usage_error(&format!(
            "invalid value '{value}' for {option}"
        )));
    }
    value
        .parse::<u64>()
        .map_err(|_| usage_error(&format!("invalid value '{value}' for {option}")))
}

fn script_anchor(script: &str) -> String {
    match Path::new(script).parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_string_lossy().into_owned(),
        _ => ".".to_string(),
    }
}

fn last_error(state: *mut elara::ElaraState) -> String {
    // SAFETY: `state` is a live state pointer.
    let message = unsafe { CStr::from_ptr(elara::elara_last_error(state)) };
    message.to_string_lossy().into_owned()
}

fn c_string_or(pointer: *const c_char, fallback: &str) -> String {
    if pointer.is_null() {
        return fallback.to_string();
    }
    // SAFETY: Non-null trace strings are valid NUL-terminated C strings.
    unsafe { CStr::from_ptr(pointer) }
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

fn report_failure(state: *mut elara::ElaraState, label: &str, status: FfiStatus) -> ExitCode {
    if status == FfiStatus::Yield {
        eprintln!("script yielded at top level");
        return ExitCode::from(1);
    }
    let message = last_error(state);
    let message = if message.is_empty() {
        "execution failed".to_string()
    } else {
        message
    };
    let count = elara::elara_get_trace(state, null_mut(), 0) as usize;
    if count > 0 {
        let empty = elara::ElaraTraceEntry {
            source_name: null(),
            fn_name: null(),
            line: 0,
            pc: 0,
            is_native: 0,
            omitted_tail_calls: 0,
        };
        let mut entries = vec![empty; count.min(64)];
        let returned =
            elara::elara_get_trace(state, entries.as_mut_ptr(), entries.len() as u16) as usize;
        entries.truncate(returned.min(entries.len()));
        if let Some(frame) = entries.iter().find(|entry| entry.line > 0) {
            let source = c_string_or(frame.source_name, "?");
            eprintln!("{source}:{}:0: {message}", frame.line);
        } else {
            eprintln!("{label}: {message}");
        }
        for frame in entries.iter().take(64) {
            let source = c_string_or(frame.source_name, "?");
            let function = c_string_or(frame.fn_name, "<anonymous>");
            eprintln!("  at {function} ({source}:{})", frame.line);
        }
        return ExitCode::from(1);
    }
    if has_location_prefix(&message) {
        eprintln!("{label}:{message}");
    } else {
        eprintln!("{label}: {message}");
    }
    ExitCode::from(1)
}

fn proto_string(pointer: *mut ObjString) -> String {
    if pointer.is_null() {
        return String::new();
    }
    // SAFETY: Non-null prototype name pointers reference live ObjString objects.
    let bytes = unsafe { (*pointer).as_bytes() };
    String::from_utf8_lossy(bytes).into_owned()
}

unsafe fn render_proto(proto: *mut ObjProto, fallback_source: &str, output: &mut String) {
    if proto.is_null() {
        return;
    }
    // SAFETY: `proto` points to a live ObjProto tree owned by the state.
    let proto_ref = unsafe { &*proto };
    let name = proto_string(proto_ref.name);
    let name = if name.is_empty() {
        "<anonymous>".to_string()
    } else {
        name
    };
    let source = proto_string(proto_ref.source_name);
    let source = if source.is_empty() {
        fallback_source.to_string()
    } else {
        source
    };
    output.push_str(&format!(
        "-- {name} ({source}) params={} max_stack={} upvals={}\n",
        proto_ref.num_params, proto_ref.max_stack_size, proto_ref.upvalue_count
    ));
    let instructions = if proto_ref.code.is_null() || proto_ref.code_count == 0 {
        &[][..]
    } else {
        // SAFETY: `code` owns `code_count` initialized instructions.
        unsafe { core::slice::from_raw_parts(proto_ref.code, proto_ref.code_count as usize) }
    };
    for (pc, instruction) in instructions.iter().enumerate() {
        output.push_str(&format!(
            "{pc}  {}  {}\n",
            proto_ref.get_line(pc as u32),
            disassemble_instruction(*instruction)
        ));
    }
    if !proto_ref.protos.is_null() {
        for index in 0..proto_ref.proto_count as usize {
            // SAFETY: `protos` owns `proto_count` live child prototype pointers.
            let child = unsafe { *proto_ref.protos.add(index) };
            // SAFETY: Child prototypes are live and owned by the parent tree.
            unsafe {
                render_proto(child, &source, output);
            }
        }
    }
}

fn disassemble_source(
    state: *mut elara::ElaraState,
    name: &str,
    source: &str,
    anchor: &str,
) -> Result<(), ExitCode> {
    let frame = Some(LoadFrame::entry(anchor.to_string()));
    // SAFETY: `state` is a live state pointer.
    let state_ref = unsafe { &mut *state };
    match elara::ffi::compile::compile_source_to_proto(state_ref, name, source, frame) {
        Ok((_compiled, proto)) => {
            let mut output = String::new();
            // SAFETY: `proto` is a live prototype tree owned by the state.
            unsafe {
                render_proto(proto, name, &mut output);
            }
            print!("{output}");
            Ok(())
        }
        Err(error) => {
            eprintln!("{name}:{}:{}: {}", error.line, error.column, error.message);
            Err(ExitCode::from(1))
        }
    }
}

fn disassemble_closure(closure: Value, fallback_source: &str) {
    if !closure.is_obj_type(ObjType::Closure) {
        return;
    }
    // SAFETY: The value tag was verified as ObjType::Closure.
    let closure_ref = unsafe { &*closure.as_obj().cast::<ObjClosure>() };
    let mut output = String::new();
    // SAFETY: The closure owns a live prototype tree.
    unsafe {
        render_proto(closure_ref.proto, fallback_source, &mut output);
    }
    print!("{output}");
}

fn execute_source(state: *mut elara::ElaraState, name: &str, source: &str) -> FfiStatus {
    let Ok(name_c) = CString::new(name) else {
        return FfiStatus::ErrSyntax;
    };
    let Ok(source_c) = CString::new(source) else {
        return FfiStatus::ErrSyntax;
    };
    let mut result = Value::NIL;
    elara::elara_eval(state, name_c.as_ptr(), source_c.as_ptr(), &mut result)
}

fn set_script_args(state: *mut elara::ElaraState, script_args: &[String]) -> Result<(), String> {
    let mut strings = Vec::with_capacity(script_args.len());
    for argument in script_args {
        strings.push(
            CString::new(argument.as_str()).map_err(|_| "argument contains NUL".to_string())?,
        );
    }
    let mut pointers: Vec<*mut c_char> = strings
        .iter()
        .map(|argument| argument.as_ptr().cast_mut())
        .collect();
    elara::elara_set_args(
        state,
        strings.len() as i32,
        if pointers.is_empty() {
            null_mut()
        } else {
            pointers.as_mut_ptr()
        },
    );
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut index = 0;
    let mut options = true;
    let mut cli = CliOptions::default();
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
                    cli.sandbox = true;
                    index += 1;
                    continue;
                }
                "--disasm" => {
                    cli.disasm = true;
                    index += 1;
                    continue;
                }
                "--gas" => {
                    let Some(value) = args.get(index + 1) else {
                        return usage_error("missing argument for --gas");
                    };
                    match parse_decimal_u64("--gas", value) {
                        Ok(limit) => cli.gas_limit = Some(limit),
                        Err(exit) => return exit,
                    }
                    index += 2;
                    continue;
                }
                "--mem-limit" => {
                    let Some(value) = args.get(index + 1) else {
                        return usage_error("missing argument for --mem-limit");
                    };
                    let limit = match parse_decimal_u64("--mem-limit", value) {
                        Ok(limit) => limit,
                        Err(exit) => return exit,
                    };
                    let Ok(limit) = usize::try_from(limit) else {
                        return usage_error(&format!("invalid value '{value}' for --mem-limit"));
                    };
                    cli.mem_limit = Some(limit);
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
                    cli.lib_flags.push(directory.clone());
                    index += 2;
                    continue;
                }
                "-e" => {
                    let Some(code) = args.get(index + 1) else {
                        return usage_error("missing argument for -e");
                    };
                    if cli.eval_code.is_some() {
                        return usage_error("duplicate -e option");
                    }
                    cli.eval_code = Some(code.clone());
                    index += 2;
                    continue;
                }
                _ if argument.starts_with('-') => {
                    return usage_error(&format!("unknown option '{argument}'"));
                }
                _ => {
                    cli.script = Some(argument.clone());
                    index += 1;
                    break;
                }
            }
        } else {
            cli.script = Some(argument.clone());
            index += 1;
            break;
        }
    }
    if cli.eval_code.is_some() && cli.script.is_some() {
        return usage_error("-e cannot be combined with a script path");
    }
    let script_args = if cli.script.is_some() {
        args[index..].to_vec()
    } else {
        Vec::new()
    };

    let anchor = match &cli.script {
        Some(script) if cli.eval_code.is_none() => script_anchor(script),
        _ => ".".to_string(),
    };
    let env_path = std::env::var("ELARA_PATH").ok();
    let env_sys_ini = std::env::var("ELARA_SYS_INI").ok();
    let search_path = match build_cli_search_path(
        &anchor,
        &cli.lib_flags,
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
    config.capabilities = if cli.sandbox {
        ELARA_CAP_SANDBOX
    } else {
        ELARA_CAP_CLI_DEFAULT
    };
    if let Some(limit) = cli.gas_limit {
        config.gas_limit = limit;
    }
    if let Some(limit) = cli.mem_limit {
        config.mem_limit_bytes = limit;
    }
    let state = elara::elara_open_with_config(&config);
    if state.is_null() {
        eprintln!("elara: Out of memory");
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
    if let Err(message) = set_script_args(state, &script_args) {
        eprintln!("elara: {message}");
        elara::elara_close(state);
        return ExitCode::from(2);
    }
    if cli.eval_code.is_none() && cli.script.is_none() {
        // SAFETY: `state` is live and no other reference is held during the REPL loop.
        let exit = elara::repl::run(unsafe { &mut *state });
        elara::elara_close(state);
        return exit;
    }

    let (label, status) = if let Some(code) = cli.eval_code {
        if cli.disasm {
            if let Err(exit) = disassemble_source(state, "-e", &code, &search_path.anchor) {
                elara::elara_close(state);
                return exit;
            }
        }
        let status = execute_source(state, "-e", &code);
        ("-e".to_string(), status)
    } else {
        let script = cli.script.expect("script is present");
        let bytes = match std::fs::read(&script) {
            Ok(bytes) => bytes,
            Err(error) => {
                eprintln!("elara: {script}: {error}");
                elara::elara_close(state);
                return ExitCode::from(2);
            }
        };
        let status = if script.ends_with(".elac") {
            let mut closure = Value::NIL;
            let mut status =
                elara::elara_load_bytecode(state, bytes.as_ptr(), bytes.len(), &mut closure);
            if status == FfiStatus::Ok {
                if cli.disasm {
                    disassemble_closure(closure, &script);
                }
                let mut result = Value::NIL;
                status = elara::elara_call(state, closure, null(), 0, &mut result);
            }
            status
        } else {
            let source = String::from_utf8_lossy(&bytes);
            if cli.disasm {
                if let Err(exit) = disassemble_source(state, &script, &source, &search_path.anchor)
                {
                    elara::elara_close(state);
                    return exit;
                }
            }
            execute_source(state, &script, &source)
        };
        (script, status)
    };
    let exit = if status == FfiStatus::Ok {
        ExitCode::SUCCESS
    } else {
        report_failure(state, &label, status)
    };
    elara::elara_close(state);
    exit
}
