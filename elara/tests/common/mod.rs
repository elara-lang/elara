#![allow(dead_code)]

use core::ffi::CStr;
use std::cell::RefCell;
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use elara::ast::{ExportItem, Expr, FnDecl, Module, Pattern, PatternKind, StmtKind, VarDecl};
use elara::compiler::{CompileError, CompiledModule, PatternBindError, compile_module};
use elara::ffi::FfiStatus;
use elara::parser::parse_module;
use elara::status::ElaraStatus;
use elara::value::{ObjArray, Value};

pub const TEST_HASH_SEED: u64 = 0x1234_5678_9ABC_DEF0;

thread_local! {
    static LAST_SOURCE_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

pub fn test_state() -> *mut elara::ElaraState {
    let mut config = elara::elara_default_config();
    config.hash_seed = TEST_HASH_SEED;
    elara::elara_open_with_config(&config)
}

pub fn last_source_error() -> String {
    LAST_SOURCE_ERROR.with(|slot| slot.borrow().clone())
}

fn state_error(state: *mut elara::ElaraState) -> String {
    // SAFETY: `state` is a live state pointer.
    unsafe { CStr::from_ptr(elara::elara_last_error(state)) }
        .to_string_lossy()
        .into_owned()
}

fn record_source_error(message: String) {
    LAST_SOURCE_ERROR.with(|slot| *slot.borrow_mut() = message);
}

pub fn run_source(src: &str) -> Result<Value, ElaraStatus> {
    let state = test_state();
    assert!(!state.is_null());
    let name = CString::new("test").expect("module name");
    let source = CString::new(src).expect("source without NUL");
    let mut result = Value::NIL;
    let status = elara::elara_eval(state, name.as_ptr(), source.as_ptr(), &mut result);
    record_source_error(state_error(state));
    let internal_status = ElaraStatus::from(status);
    elara::elara_close(state);
    if status == FfiStatus::Ok {
        Ok(result)
    } else {
        Err(internal_status)
    }
}

pub fn compile_to_bytes(src: &str) -> Vec<u8> {
    let state = test_state();
    assert!(!state.is_null());
    let name = CString::new("test").expect("module name");
    let source = CString::new(src).expect("source without NUL");
    let mut buffer: *mut u8 = core::ptr::null_mut();
    let mut length = 0usize;
    let status = elara::elara_compile_to_bytecode(
        state,
        name.as_ptr(),
        source.as_ptr(),
        &mut buffer,
        &mut length,
    );
    assert_eq!(
        status,
        FfiStatus::Ok,
        "compile failed: {}",
        state_error(state)
    );
    let bytes = if buffer.is_null() || length == 0 {
        Vec::new()
    } else {
        // SAFETY: The compiler returned a readable buffer of `length` bytes.
        unsafe { core::slice::from_raw_parts(buffer, length) }.to_vec()
    };
    elara::elara_free_buffer(state, buffer, length);
    elara::elara_close(state);
    bytes
}

pub fn run_bytes(bytes: &[u8]) -> Result<Value, ElaraStatus> {
    let state = test_state();
    assert!(!state.is_null());
    let mut closure = Value::NIL;
    let load_status = elara::elara_load_bytecode(state, bytes.as_ptr(), bytes.len(), &mut closure);
    if load_status != FfiStatus::Ok {
        record_source_error(state_error(state));
        let internal_status = ElaraStatus::from(load_status);
        elara::elara_close(state);
        return Err(internal_status);
    }
    let mut result = Value::NIL;
    let status = elara::elara_call(state, closure, core::ptr::null(), 0, &mut result);
    record_source_error(state_error(state));
    let internal_status = ElaraStatus::from(status);
    elara::elara_close(state);
    if status == FfiStatus::Ok {
        Ok(result)
    } else {
        Err(internal_status)
    }
}

pub fn assert_error(status: ElaraStatus, message: &str, src: &str) {
    let actual_status = match run_source(src) {
        Ok(_) => panic!("expected status {status:?} for source {src:?}, but execution succeeded"),
        Err(status) => status,
    };
    assert_eq!(actual_status, status, "source={src}");
    let actual_message = last_source_error();
    assert_eq!(actual_message, message, "source={src}");
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn with_temp_dir<T>(f: impl FnOnce(&Path) -> T) -> T {
    static NEXT_ID: AtomicU64 = AtomicU64::new(0);
    let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    let directory = std::env::temp_dir().join(format!("elara-test-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("create temporary directory");
    let _guard = TempDirGuard(directory.clone());
    f(&directory)
}

pub fn assert_no_bytes_leak(state: *mut elara::ElaraState) {
    assert!(!state.is_null());
    let recorded = elara::elara_get_bytes_allocated(state);
    elara::elara_gc_collect(state);
    let baseline = elara::elara_get_bytes_allocated(state);
    assert_eq!(
        baseline, recorded,
        "bytes allocated changed after GC: recorded={recorded}, baseline={baseline}"
    );
}

fn resolve_header_dir(header_dir: &Path) -> PathBuf {
    if header_dir.is_absolute() || header_dir.exists() {
        return header_dir.to_path_buf();
    }
    if let Ok(manifest) = std::env::var("CARGO_MANIFEST_DIR") {
        let manifest_dir = Path::new(&manifest);
        let candidate = manifest_dir.join(header_dir);
        if candidate.exists() {
            return candidate;
        }
        if let Some(parent) = manifest_dir.parent() {
            let candidate = parent.join(header_dir);
            if candidate.exists() {
                return candidate;
            }
        }
    }
    header_dir.to_path_buf()
}

pub fn compile_c(source: &str, header_dir: &Path, cpp: bool) -> Result<(), String> {
    let compiler = std::env::var("CC")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "cc".to_string());
    let header_dir = resolve_header_dir(header_dir);
    with_temp_dir(|directory| {
        let extension = if cpp { "cpp" } else { "c" };
        let source_path = directory.join(format!("header_check.{extension}"));
        std::fs::write(&source_path, source)
            .map_err(|error| format!("failed to write {}: {error}", source_path.display()))?;
        let output = Command::new(&compiler)
            .arg(if cpp { "-std=c++17" } else { "-std=c99" })
            .args(["-Wall", "-Wextra", "-Werror", "-fsyntax-only", "-I"])
            .arg(&header_dir)
            .arg(&source_path)
            .output()
            .map_err(|error| format!("failed to run {compiler}: {error}"))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!(
                "{compiler} failed:\n{}",
                String::from_utf8_lossy(&output.stderr)
            ))
        }
    })
}

pub fn parse_ok(source: &str) -> Module {
    parse_module(source).unwrap_or_else(|error| panic!("parse failed: {}", error.message))
}

pub fn parse_expression(source: &str) -> Expr {
    let module = parse_ok(&format!("let value = {source}\n"));
    match &module.statements[0].kind {
        StmtKind::Var(var) => var.init.clone().expect("initializer"),
        _ => panic!("expected let"),
    }
}

pub fn parse_for_iterable_expression(source: &str) -> Expr {
    let module = parse_ok(&format!("for item in {source} {{}}\n"));
    match &module.statements[0].kind {
        StmtKind::For(for_stmt) => (*for_stmt.iterable).clone(),
        _ => panic!("expected for"),
    }
}

pub fn compile_source(source: &str) -> Result<CompiledModule, CompileError> {
    compile_module(&parse_ok(source))
}

pub fn pattern_contains(pattern: &Pattern, name: &str) -> bool {
    match &pattern.kind {
        PatternKind::Ident { name: bound, .. } => bound == name,
        PatternKind::Tuple(elements) | PatternKind::Or(elements) => elements
            .iter()
            .any(|element| pattern_contains(element, name)),
        PatternKind::Array { elements, rest } => {
            elements
                .iter()
                .any(|element| pattern_contains(element, name))
                || matches!(rest, Some(Some(bound)) if bound == name)
        }
        PatternKind::Struct { fields, .. } => fields
            .iter()
            .any(|field| pattern_contains(&field.pattern, name)),
        PatternKind::Enum { payload, .. } => match payload {
            elara::ast::EnumPatternPayload::Unit => false,
            elara::ast::EnumPatternPayload::Tuple(elements) => elements
                .iter()
                .any(|element| pattern_contains(element, name)),
            elara::ast::EnumPatternPayload::Struct { fields, .. } => fields
                .iter()
                .any(|field| pattern_contains(&field.pattern, name)),
        },
        PatternKind::Wildcard | PatternKind::Literal(_) => false,
    }
}

pub fn find_var<'a>(module: &'a Module, name: &str) -> &'a VarDecl {
    for statement in &module.statements {
        if let StmtKind::Var(var) = &statement.kind
            && pattern_contains(&var.pattern, name)
        {
            return var;
        }
    }
    panic!("missing binding {name}");
}

pub fn find_var_with_pattern(module: &Module, predicate: impl Fn(&Pattern) -> bool) -> &VarDecl {
    for statement in &module.statements {
        if let StmtKind::Var(var) = &statement.kind
            && predicate(&var.pattern)
        {
            return var;
        }
    }
    panic!("missing pattern binding");
}

pub fn find_fn<'a>(module: &'a Module, name: &str) -> &'a FnDecl {
    for statement in &module.statements {
        match &statement.kind {
            StmtKind::Fn(decl) if decl.name == name => return decl,
            StmtKind::Export(export) => {
                if let ExportItem::Fn(decl) = &export.item
                    && decl.name == name
                {
                    return decl;
                }
            }
            _ => {}
        }
    }
    panic!("missing function {name}");
}

pub fn assert_pattern_failure(result: Result<Vec<(String, Value)>, PatternBindError>) {
    let error = result.expect_err("expected pattern failure");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "Pattern match failed");
}

pub fn assert_compile_error(source: &str, status: ElaraStatus, message: &str) {
    let error = compile_source(source).expect_err("expected compile error");
    assert_eq!(error.status, status, "source={source}");
    assert_eq!(error.message, message, "source={source}");
}

pub fn assert_syntax_error(source: &str, message: &str) {
    assert_compile_error(source, ElaraStatus::ErrSyntax, message);
}

pub fn array_values(value: Value) -> Vec<Value> {
    // SAFETY: The test only calls this on values known to be arrays.
    let array = unsafe { &*value.as_obj().cast::<ObjArray>() };
    if array.data.is_null() || array.len == 0 {
        return Vec::new();
    }
    // SAFETY: `data` owns `len` initialized Value slots.
    unsafe { core::slice::from_raw_parts(array.data, array.len as usize).to_vec() }
}
