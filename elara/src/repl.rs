use std::io::{BufRead, Write};
use std::process::ExitCode;

use crate::ast::{Expr, StmtKind};
use crate::compiler::{
    CompileError, Instruction, LoadFrame, ModuleInterface, OP_RETURN, ProtoBuilder, ProtoContext,
    emit_expr_sequence,
};
use crate::ffi::compile::{closure_from_proto, compile_source_to_proto};
use crate::ffi::state::ElaraState;
use crate::parser::parse_module;
use crate::status::ElaraStatus;
use crate::value::{ObjString, ObjType, Value};
use crate::vm::RaisedError;

fn continuation_state(source: &str) -> bool {
    let bytes = source.as_bytes();
    let mut stack: Vec<u8> = Vec::new();
    let mut index = 0usize;
    let mut in_string = false;
    let mut string_quote = 0u8;
    let mut in_block_comment = 0usize;
    while index < bytes.len() {
        let byte = bytes[index];
        if in_block_comment > 0 {
            if byte == b'/' && bytes.get(index + 1) == Some(&b'*') {
                in_block_comment += 1;
                index += 2;
                continue;
            }
            if byte == b'*' && bytes.get(index + 1) == Some(&b'/') {
                in_block_comment -= 1;
                index += 2;
                continue;
            }
            index += 1;
            continue;
        }
        if in_string {
            if byte == b'\\' && string_quote == b'"' {
                index += 2;
                continue;
            }
            if byte == string_quote {
                if bytes.get(index + 1) == Some(&string_quote)
                    && bytes.get(index + 2) == Some(&string_quote)
                {
                    in_string = false;
                    index += 3;
                    continue;
                }
                if string_quote == b'"'
                    && bytes.get(index + 1) == Some(&b'"')
                    && bytes.get(index + 2) == Some(&b'"')
                {
                    in_string = false;
                    index += 3;
                    continue;
                }
                in_string = false;
                index += 1;
                continue;
            }
            index += 1;
            continue;
        }
        if byte == b'/' && bytes.get(index + 1) == Some(&b'/') {
            while index < bytes.len() && bytes[index] != b'\n' {
                index += 1;
            }
            continue;
        }
        if byte == b'/' && bytes.get(index + 1) == Some(&b'*') {
            in_block_comment = 1;
            index += 2;
            continue;
        }
        match byte {
            b'\'' | b'"' => {
                if bytes.get(index + 1) == Some(&byte) && bytes.get(index + 2) == Some(&byte) {
                    in_string = true;
                    string_quote = byte;
                    index += 3;
                } else {
                    in_string = true;
                    string_quote = byte;
                    index += 1;
                }
                continue;
            }
            b'{' => stack.push(b'}'),
            b'(' => stack.push(b')'),
            b'[' => stack.push(b']'),
            b'}' | b')' | b']' if stack.last() == Some(&byte) => {
                stack.pop();
            }
            _ => {}
        }
        index += 1;
    }
    if in_string || in_block_comment > 0 || !stack.is_empty() {
        return true;
    }
    let trimmed = source.trim_end();
    if trimmed.is_empty() {
        return false;
    }
    matches!(
        trimmed.as_bytes().last(),
        Some(
            b'+' | b'-'
                | b'*'
                | b'/'
                | b'%'
                | b'^'
                | b'&'
                | b'|'
                | b'~'
                | b'<'
                | b'>'
                | b'='
                | b'!'
                | b'?'
                | b':'
                | b'.'
                | b','
        )
    )
}

fn report_compile_error(error: &CompileError) -> bool {
    eprintln!("{}:{}: {}", error.line, error.column, error.message);
    error.status == ElaraStatus::ErrGas || error.status == ElaraStatus::ErrOom
}

fn report_runtime_error(state: &mut ElaraState, error: &RaisedError) -> bool {
    let mut line = 0;
    for entry in state.trace_entries() {
        if entry.line > 0 {
            line = entry.line;
            break;
        }
    }
    if line > 0 {
        eprintln!("{line}:0: {}", error.message);
    } else {
        eprintln!("0:0: {}", error.message);
    }
    error.status == ElaraStatus::ErrGas
}

fn print_value(state: &mut ElaraState, value: Value) {
    state.host_roots.push(value);
    let rendered = state.format_value(value);
    state.host_roots.pop();
    match rendered {
        Ok(value) if value.is_obj_type(ObjType::String) => {
            // SAFETY: `value` was verified as ObjType::String.
            let bytes = unsafe { (*value.as_obj().cast::<ObjString>()).as_bytes() };
            let stdout = std::io::stdout();
            let mut output = stdout.lock();
            let _ = output.write_all(bytes);
            let _ = output.write_all(b"\n");
        }
        Ok(_) => {}
        Err(error) => {
            eprintln!("0:0: {}", error.message);
        }
    }
}

enum EvalFailure {
    Compile(CompileError),
    Runtime(RaisedError),
}

fn emit_expression(state: &mut ElaraState, expression: &Expr) -> Result<Value, EvalFailure> {
    let mut builder = ProtoBuilder::new("<repl>");
    builder.source_name = "<repl>".to_string();
    builder.max_stack_size = 255;
    let proto = {
        let mut context = ProtoContext::new(
            &mut state.alloc,
            &mut state.all_objects,
            &mut state.pool,
            state.gc_color,
        );
        let interface = ModuleInterface::default();
        emit_expr_sequence(&mut builder, &mut context, &interface, expression, 0)
            .map_err(EvalFailure::Compile)?;
        builder.emit(
            Instruction::make_abc(OP_RETURN, 0, 1, 0),
            expression.span.line,
        );
        builder.build(&mut context).map_err(EvalFailure::Compile)?
    };
    let closure = closure_from_proto(state, proto).map_err(EvalFailure::Compile)?;
    state
        .execute_callable_value(closure, &[])
        .map_err(EvalFailure::Runtime)
}

fn process_submission(state: &mut ElaraState, source: &str) -> Option<ExitCode> {
    let module = match parse_module(source) {
        Ok(module) => module,
        Err(error) => {
            eprintln!("{}:{}: {}", error.line, error.column, error.message);
            return None;
        }
    };
    let frame = state
        .module_anchor
        .as_ref()
        .map(LoadFrame::entry)
        .unwrap_or_else(|| LoadFrame::entry("."));
    let single_expression =
        module.statements.len() == 1 && matches!(module.statements[0].kind, StmtKind::Expr(_));
    if single_expression {
        if let Err(error) = compile_source_to_proto(state, "<repl>", source, Some(frame.clone())) {
            if report_compile_error(&error) {
                return Some(ExitCode::from(1));
            }
            return None;
        }
        let StmtKind::Expr(expr_stmt) = &module.statements[0].kind else {
            return None;
        };
        match emit_expression(state, &expr_stmt.expr) {
            Ok(value) => print_value(state, value),
            Err(EvalFailure::Compile(error)) => {
                if report_compile_error(&error) {
                    return Some(ExitCode::from(1));
                }
            }
            Err(EvalFailure::Runtime(error)) => {
                if report_runtime_error(state, &error) {
                    return Some(ExitCode::from(1));
                }
            }
        }
        return None;
    }

    let proto = match compile_source_to_proto(state, "<repl>", source, Some(frame.clone())) {
        Ok((_compiled, proto)) => proto,
        Err(error) => {
            if report_compile_error(&error) {
                return Some(ExitCode::from(1));
            }
            return None;
        }
    };
    let closure = match closure_from_proto(state, proto) {
        Ok(closure) => closure,
        Err(error) => {
            if report_compile_error(&error) {
                return Some(ExitCode::from(1));
            }
            return None;
        }
    };
    state.module_frames.push(frame);
    let result = state.execute_callable_value(closure, &[]);
    state.module_frames.pop();
    if let Err(error) = result
        && report_runtime_error(state, &error)
    {
        return Some(ExitCode::from(1));
    }
    None
}

pub fn run(state: &mut ElaraState) -> ExitCode {
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let mut buffer = String::new();
    loop {
        let prompt = if buffer.is_empty() {
            "elara> "
        } else {
            "....> "
        };
        let stdout = std::io::stdout();
        let mut output = stdout.lock();
        let _ = output.write_all(prompt.as_bytes());
        let _ = output.flush();
        drop(output);
        let mut line = String::new();
        match input.read_line(&mut line) {
            Ok(0) => return ExitCode::SUCCESS,
            Ok(_) => {}
            Err(_) => return ExitCode::SUCCESS,
        }
        if buffer.is_empty() {
            let command = line.trim();
            if command == ":quit" {
                return ExitCode::SUCCESS;
            }
            if command == ":help" {
                println!(
                    "REPL commands:\n  :help  show this help\n  :quit  exit\nMulti-line braces, parentheses, and brackets continue with ....>"
                );
                continue;
            }
        }
        buffer.push_str(&line);
        if continuation_state(&buffer) {
            continue;
        }
        let submission = std::mem::take(&mut buffer);
        if submission.trim().is_empty() {
            continue;
        }
        if let Some(exit) = process_submission(state, &submission) {
            return exit;
        }
    }
}
