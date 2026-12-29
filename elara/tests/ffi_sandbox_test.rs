use core::ffi::{CStr, c_char, c_void};
use core::ptr::{NonNull, null, null_mut};
use std::ffi::CString;
use std::mem::size_of;
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use elara::compiler::{
    DeferFailure, DeferRuntime, Instruction, OP_ADD, OP_CALL, OP_FORLOOP, OP_FORPREP, OP_JMP,
    OP_LOADI, OP_LOADNIL, OP_MOVE, OP_PCALL, OP_RETURN, OP_TAILCALL, OP_YIELD, ProtoBuilder,
    ProtoContext,
};
use elara::ffi::{
    ELARA_HOOK_CALL, ELARA_HOOK_COUNT, ELARA_HOOK_LINE, ELARA_HOOK_RET, ElaraCallContext,
    ElaraConfig, ElaraDebugEvent, ElaraFrameInfo, ElaraState, ElaraTraceEntry, ElaraUserdataDesc,
    FfiStatus,
};
use elara::gc::default_alloc_fn;
use elara::status::ElaraStatus;
use elara::value::{GcHeader, ObjString, ObjType, Value, table_from_entries};
use elara::vm::{
    ELARA_CAP_ALL, ELARA_CAP_BIT, ELARA_CAP_CLI_DEFAULT, ELARA_CAP_EMBEDDED_DEFAULT,
    ELARA_CAP_MATH, ELARA_CAP_NATIVE, ELARA_CAP_SAFE_DEFAULT, ELARA_CAP_SANDBOX, ELARA_CAP_STDIO,
    ELARA_CAP_STRING, ELARA_CAP_SYS_ENV, ELARA_CAP_TABLE, ModuleCache, ModuleError, ObjClosure,
    PreludeBinding, PreludeRegistry, Vm, table_is_frozen,
};

use elara::stdlib::{SysContext, SysModule};

mod common;
mod stdlib_cases;

fn build_test_closure(state: *mut ElaraState, builder: ProtoBuilder) -> Value {
    // SAFETY: `state` was returned by `elara_open` and remains open.
    let state_ref = unsafe { &mut *state };
    let mut context = ProtoContext::new(
        &mut state_ref.alloc,
        &mut state_ref.all_objects,
        &mut state_ref.pool,
        state_ref.gc_color,
    );
    let proto = builder.build(&mut context).expect("prototype");
    let closure = unsafe {
        ObjClosure::allocate(
            &mut state_ref.alloc,
            &mut state_ref.all_objects,
            state_ref.gc_color,
            proto,
        )
    }
    .expect("closure");
    Value::from_obj(
        NonNull::new(closure.cast::<GcHeader>()).unwrap(),
        ObjType::Closure,
    )
}

static LIVE_BLOCKS: AtomicUsize = AtomicUsize::new(0);
static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static FREES: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn counting_alloc(
    ud: *mut c_void,
    ptr: *mut c_void,
    old_size: usize,
    new_size: usize,
) -> *mut c_void {
    if new_size == 0 {
        if !ptr.is_null() {
            LIVE_BLOCKS.fetch_sub(1, Ordering::SeqCst);
            LIVE_BYTES.fetch_sub(old_size, Ordering::SeqCst);
            FREES.fetch_add(1, Ordering::SeqCst);
        }
        // SAFETY: Forwarded to the default allocator with caller-guaranteed layout.
        return unsafe { default_alloc_fn(ud, ptr, old_size, new_size) };
    }
    // SAFETY: Forwarded to the default allocator with caller-guaranteed layout.
    let result = unsafe { default_alloc_fn(ud, ptr, old_size, new_size) };
    if result.is_null() {
        return result;
    }
    if ptr.is_null() || old_size == 0 {
        LIVE_BLOCKS.fetch_add(1, Ordering::SeqCst);
        LIVE_BYTES.fetch_add(new_size, Ordering::SeqCst);
        ALLOCATIONS.fetch_add(1, Ordering::SeqCst);
    } else if new_size >= old_size {
        LIVE_BYTES.fetch_add(new_size - old_size, Ordering::SeqCst);
    } else {
        LIVE_BYTES.fetch_sub(old_size - new_size, Ordering::SeqCst);
    }
    result
}

fn reset_counters() {
    LIVE_BLOCKS.store(0, Ordering::SeqCst);
    LIVE_BYTES.store(0, Ordering::SeqCst);
    ALLOCATIONS.store(0, Ordering::SeqCst);
    FREES.store(0, Ordering::SeqCst);
}

#[test]
fn ffi_header_compiles_as_c99_and_abi_version_matches_header_macro() {
    let manifest = env!("CARGO_MANIFEST_DIR");
    let include_dir = format!("{manifest}/include");
    let source = r#"
#include "elara.h"
#if ELARA_API_VERSION != 1u
#error "unexpected API version"
#endif
int main(void) {
    elara_Config cfg = elara_default_config();
    elara_State* state = elara_open_with_config(&cfg);
    if (state != 0) {
        elara_close(state);
    }
    return ELARA_API_VERSION == elara_abi_version() ? 0 : 1;
}
"#;
    let source_path =
        std::env::temp_dir().join(format!("elara_ffi_header_{}.c", std::process::id()));
    std::fs::write(&source_path, source).expect("write C source");
    let status = Command::new("cc")
        .args([
            "-std=c99",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-pedantic",
            "-fsyntax-only",
            "-I",
            &include_dir,
        ])
        .arg(&source_path)
        .status()
        .expect("run C compiler");
    let _ = std::fs::remove_file(&source_path);
    assert!(status.success(), "C99 header compilation failed");
    assert_eq!(elara::elara_abi_version(), 1);
    let version = unsafe { CStr::from_ptr(elara::elara_version()) };
    assert_eq!(version.to_str().expect("version UTF-8"), "Elara 1.0.0");
    let config = elara::elara_default_config();
    assert!(config.alloc_fn.is_none());
    assert!(config.alloc_ud.is_null());
    assert_eq!(config.mem_limit_bytes, 0);
    assert_eq!(config.gas_limit, 0);
    assert_eq!(config.pause_budget_us, 500);
    assert_eq!(
        config.capabilities,
        ELARA_CAP_SAFE_DEFAULT | ELARA_CAP_STDIO | ELARA_CAP_SYS_ENV
    );
    assert_eq!(config.hash_seed, 0x9E37_79B9_7F4A_7C15);
}

#[test]
fn header_compiles_as_c99_and_cpp_with_warnings_denied() {
    let source = r#"
#include "elara.h"
int main(void) {
    elara_Config config = elara_default_config();
    (void)config;
    return ELARA_API_VERSION == elara_abi_version() ? 0 : 1;
}
"#;
    let header_dir = std::path::Path::new("elara/include");
    common::compile_c(source, header_dir, false).expect("C99 header check");
    common::compile_c(source, header_dir, true).expect("C++17 header check");
}

#[test]
fn ffi_containers_strings_conversions_and_type_predicates_validate_arguments() {
    use elara::ffi::FfiStatus;
    use elara::value::Value;
    use elara::{
        elara_array_get, elara_array_len, elara_array_push, elara_get_bool, elara_is_array,
        elara_is_bool, elara_is_enum, elara_is_fiber, elara_is_float, elara_is_function,
        elara_is_int, elara_is_nil, elara_is_number, elara_is_string, elara_is_struct,
        elara_is_table, elara_is_tuple, elara_is_userdata, elara_new_array, elara_new_table,
        elara_table_get, elara_table_set, elara_to_float, elara_to_int, elara_to_string,
        elara_type_name, elara_val_bool, elara_val_float, elara_val_int, elara_val_nil,
        elara_val_string,
    };

    let state = elara::elara_open();
    assert!(!state.is_null());

    let nil = elara_val_nil();
    let true_value = elara_val_bool(true);
    let small_int = elara_val_int(state, 42);
    let boxed_int = elara_val_int(state, 1_i64 << 50);
    let float_value = elara_val_float(1.5);
    let nan_value = elara_val_float(f64::NAN);
    let short_text = b"hello";
    let long_text = [b'x'; 80];
    let string_value = elara_val_string(state, short_text.as_ptr().cast(), short_text.len());
    let long_value = elara_val_string(state, long_text.as_ptr().cast(), long_text.len());

    assert!(elara_is_nil(nil) && !elara_is_nil(small_int));
    assert!(elara_is_bool(true_value) && elara_get_bool(true_value));
    assert!(!elara_get_bool(small_int));
    assert!(elara_is_int(small_int) && elara_is_int(boxed_int));
    assert_eq!(boxed_int.to_i64(), Some(1_i64 << 50));
    assert!(elara_is_float(float_value) && elara_is_float(nan_value));
    assert!(elara_is_number(small_int) && elara_is_number(float_value));
    assert!(elara_is_string(string_value) && elara_is_string(long_value));
    assert_eq!(
        unsafe { CStr::from_ptr(elara_type_name(state, small_int)) }
            .to_str()
            .unwrap(),
        "int"
    );
    assert_eq!(
        unsafe { CStr::from_ptr(elara_type_name(state, string_value)) }
            .to_str()
            .unwrap(),
        "string"
    );
    assert_eq!(
        unsafe { CStr::from_ptr(elara_type_name(null_mut(), nil)) }
            .to_str()
            .unwrap(),
        ""
    );

    let array = elara_new_array(state, 2);
    assert!(elara_is_array(state, array));
    assert_eq!(elara_array_len(state, array), 0);
    assert_eq!(elara_array_push(state, array, small_int), FfiStatus::Ok);
    assert_eq!(elara_array_push(state, array, string_value), FfiStatus::Ok);
    assert_eq!(elara_array_len(state, array), 2);
    let mut element = Value::NIL;
    assert_eq!(
        elara_array_get(state, array, 1, &mut element),
        FfiStatus::Ok
    );
    assert_eq!(element, string_value);
    assert_eq!(
        elara_array_get(state, array, 2, &mut element),
        FfiStatus::ErrRuntime
    );
    assert_eq!(elara_array_push(state, nil, nil), FfiStatus::ErrType);
    assert_eq!(elara_array_len(state, nil), 0);

    let table = elara_new_table(state);
    assert!(elara_is_table(state, table));
    let key = elara_val_int(state, 7);
    assert_eq!(
        elara_table_set(state, table, key, true_value),
        FfiStatus::Ok
    );
    let mut stored = Value::NIL;
    assert_eq!(
        elara_table_get(state, table, key, &mut stored),
        FfiStatus::Ok
    );
    assert_eq!(stored, true_value);
    assert_eq!(
        elara_table_set(state, table, nil, true_value),
        FfiStatus::ErrRuntime
    );
    assert_eq!(
        elara_table_get(state, nil, key, &mut stored),
        FfiStatus::ErrType
    );
    elara::value::table_freeze(table).expect("freeze table");
    assert_eq!(
        elara_table_set(state, table, key, nil),
        FfiStatus::ErrRuntime
    );

    let mut ok = false;
    assert_eq!(elara_to_int(state, small_int, &mut ok), 42);
    assert!(ok);
    assert_eq!(elara_to_int(state, elara_val_float(3.9), &mut ok), 3);
    assert!(ok);
    let numeric_text = b"0x20";
    let numeric = elara_val_string(state, numeric_text.as_ptr().cast(), numeric_text.len());
    assert_eq!(elara_to_int(state, numeric, &mut ok), 32);
    assert!(ok);
    assert_eq!(elara_to_int(state, nil, &mut ok), 0);
    assert!(!ok);
    assert_eq!(elara_to_float(state, small_int, &mut ok), 42.0);
    assert!(ok);
    let decimal_text = b"2.5";
    let decimal = elara_val_string(state, decimal_text.as_ptr().cast(), decimal_text.len());
    assert_eq!(elara_to_float(state, decimal, &mut ok), 2.5);
    assert!(ok);
    assert_eq!(elara_to_float(state, nil, &mut ok), 0.0);
    assert!(!ok);

    let mut len = 0usize;
    let rendered = elara_to_string(state, small_int, &mut len);
    assert!(!rendered.is_null());
    let bytes = unsafe { core::slice::from_raw_parts(rendered.cast::<u8>(), len) };
    assert_eq!(bytes, b"42");
    assert_eq!(unsafe { *rendered.cast::<u8>().add(len) }, 0);
    let rendered = elara_to_string(state, array, &mut len);
    assert!(!rendered.is_null());
    let bytes = unsafe { core::slice::from_raw_parts(rendered.cast::<u8>(), len) };
    assert_eq!(bytes, b"<array>");
    let rendered = elara_to_string(state, table, &mut len);
    let bytes = unsafe { core::slice::from_raw_parts(rendered.cast::<u8>(), len) };
    assert_eq!(bytes, b"<table>");

    assert!(!elara_is_function(state, array));
    assert!(!elara_is_struct(state, array));
    assert!(!elara_is_enum(state, array));
    assert!(!elara_is_tuple(state, array));
    assert!(!elara_is_fiber(state, array));
    assert!(!elara_is_userdata(state, array));
    assert!(elara_val_int(null_mut(), 1).is_nil());
    assert!(elara_new_array(null_mut(), 0).is_nil());
    assert_eq!(
        elara_array_push(null_mut(), array, small_int),
        FfiStatus::ErrRuntime
    );
    elara::elara_close(state);
}

static NATIVE_CALLS: AtomicUsize = AtomicUsize::new(0);
static NATIVE_ARGC: AtomicUsize = AtomicUsize::new(0);
static NATIVE_ARG0: AtomicU64 = AtomicU64::new(0);
static NATIVE_ARG1: AtomicU64 = AtomicU64::new(0);
static NATIVE_OUT_OF_RANGE_NIL: AtomicBool = AtomicBool::new(false);
static NATIVE_USERDATA: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn native_inspect(
    _state: *mut ElaraState,
    context: *mut ElaraCallContext,
) -> FfiStatus {
    NATIVE_CALLS.fetch_add(1, Ordering::SeqCst);
    NATIVE_ARGC.store(elara::elara_argc(context) as usize, Ordering::SeqCst);
    NATIVE_ARG0.store(elara::elara_arg(context, 0).0, Ordering::SeqCst);
    NATIVE_ARG1.store(elara::elara_arg(context, 1).0, Ordering::SeqCst);
    NATIVE_OUT_OF_RANGE_NIL.store(elara::elara_arg(context, 99).is_nil(), Ordering::SeqCst);
    NATIVE_USERDATA.store(
        elara::elara_context_userdata(context) as usize,
        Ordering::SeqCst,
    );
    FfiStatus::Ok
}

unsafe extern "C" fn native_sum(
    state: *mut ElaraState,
    context: *mut ElaraCallContext,
) -> FfiStatus {
    let mut ok0 = false;
    let mut ok1 = false;
    let first = elara::elara_to_int(state, elara::elara_arg(context, 0), &mut ok0);
    let second = elara::elara_to_int(state, elara::elara_arg(context, 1), &mut ok1);
    if !ok0 || !ok1 {
        return FfiStatus::ErrType;
    }
    elara::elara_return(context, elara::elara_val_int(state, first + second));
    FfiStatus::Ok
}

unsafe extern "C" fn native_requires_two(
    state: *mut ElaraState,
    context: *mut ElaraCallContext,
) -> FfiStatus {
    if elara::elara_argc(context) != 2 {
        let message = b"expected 2 arguments";
        let text = elara::elara_val_string(state, message.as_ptr().cast(), message.len());
        elara::elara_set_error(state, text);
        return FfiStatus::ErrRuntime;
    }
    elara::elara_return(context, elara::elara_arg(context, 0));
    FfiStatus::Ok
}

unsafe extern "C" fn native_default_error(
    _state: *mut ElaraState,
    _context: *mut ElaraCallContext,
) -> FfiStatus {
    FfiStatus::ErrRuntime
}

unsafe extern "C" fn native_custom_error(
    state: *mut ElaraState,
    _context: *mut ElaraCallContext,
) -> FfiStatus {
    let message = b"boom";
    let payload = elara::elara_val_string(state, message.as_ptr().cast(), message.len());
    elara::elara_set_error(state, payload);
    FfiStatus::ErrType
}

unsafe extern "C" fn native_gas_error(
    _state: *mut ElaraState,
    _context: *mut ElaraCallContext,
) -> FfiStatus {
    FfiStatus::ErrGas
}

fn error_payload_text(value: Value) -> String {
    assert!(value.is_obj_type(ObjType::String));
    // SAFETY: The value tag was verified as ObjType::String.
    let bytes = unsafe { (*value.as_obj().cast::<ObjString>()).as_bytes() };
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn ffi_native_functions_receive_zero_based_args_set_results_and_errors() {
    let state = elara::elara_open();
    assert!(!state.is_null());
    let sentinel = 0x1234usize as *mut c_void;
    let arg0 = elara::elara_val_int(state, 10);
    let arg1 = elara::elara_val_int(state, 32);
    let inspect = elara::elara_val_native_fn(state, Some(native_inspect), sentinel);
    let sum = elara::elara_val_native_fn(state, Some(native_sum), sentinel);
    let requires_two = elara::elara_val_native_fn(state, Some(native_requires_two), sentinel);
    let default_error = elara::elara_val_native_fn(state, Some(native_default_error), sentinel);
    let custom_error = elara::elara_val_native_fn(state, Some(native_custom_error), sentinel);
    let gas_error = elara::elara_val_native_fn(state, Some(native_gas_error), sentinel);
    assert!(elara::elara_is_function(state, sum));
    assert!(elara::elara_val_native_fn(state, None, null_mut()).is_nil());
    assert_eq!(elara::elara_argc(null()), 0);
    assert!(elara::elara_arg(null(), 0).is_nil());
    assert!(elara::elara_context_userdata(null()).is_null());
    elara::elara_return(null_mut(), arg0);
    elara::elara_set_error(null_mut(), arg0);

    NATIVE_CALLS.store(0, Ordering::SeqCst);
    {
        // SAFETY: `state` was returned by `elara_open` and remains open.
        let state_ref = unsafe { &mut *state };
        let mut vm = Vm::new(
            &mut state_ref.alloc,
            &mut state_ref.all_objects,
            &mut state_ref.pool,
            state_ref.gc_color,
        );
        let inspected = vm.execute(inspect, &[arg0, arg1]).expect("inspect native");
        assert!(inspected.is_nil());
        assert_eq!(NATIVE_CALLS.load(Ordering::SeqCst), 1);
        assert_eq!(NATIVE_ARGC.load(Ordering::SeqCst), 2);
        assert_eq!(NATIVE_ARG0.load(Ordering::SeqCst), arg0.0);
        assert_eq!(NATIVE_ARG1.load(Ordering::SeqCst), arg1.0);
        assert!(NATIVE_OUT_OF_RANGE_NIL.load(Ordering::SeqCst));
        assert_eq!(NATIVE_USERDATA.load(Ordering::SeqCst), sentinel as usize);

        let summed = vm.execute(sum, &[arg0, arg1]).expect("sum native");
        assert_eq!(summed.to_i64(), Some(42));

        let arity_error = vm.execute(requires_two, &[arg0]).expect_err("arity error");
        assert_eq!(arity_error.status, ElaraStatus::ErrRuntime);
        assert_eq!(
            error_payload_text(arity_error.payload),
            "expected 2 arguments"
        );
        let requires = vm.execute(requires_two, &[arg0, arg1]).expect("two args");
        assert_eq!(requires.to_i64(), Some(10));

        let default = vm
            .execute(default_error, &[])
            .expect_err("default native error");
        assert_eq!(default.status, ElaraStatus::ErrRuntime);
        assert_eq!(default.message, "Native error");
        assert_eq!(error_payload_text(default.payload), "Native error");

        let custom = vm
            .execute(custom_error, &[])
            .expect_err("custom native error");
        assert_eq!(custom.status, ElaraStatus::ErrType);
        assert_eq!(custom.message, "boom");
        assert_eq!(error_payload_text(custom.payload), "boom");

        let gas = vm.execute(gas_error, &[]).expect_err("gas native error");
        assert_eq!(gas.status, ElaraStatus::ErrGas);
        assert!(!elara::vm::is_catchable_status(gas.status));
    }
    elara::elara_close(state);
}

static UD_FINALIZE_COUNT: AtomicUsize = AtomicUsize::new(0);
static UD_FINALIZE_SIZE: AtomicUsize = AtomicUsize::new(0);
static UD_FINALIZE_SUM: AtomicUsize = AtomicUsize::new(0);
static UD_TRACE_COUNT: AtomicUsize = AtomicUsize::new(0);
static UD_TRACE_CHILD: AtomicU64 = AtomicU64::new(0);

#[repr(C)]
struct ChildPayload {
    child: Value,
}

unsafe extern "C" fn finalize_userdata(_state: *mut ElaraState, data: *mut c_void, size: usize) {
    UD_FINALIZE_COUNT.fetch_add(1, Ordering::SeqCst);
    UD_FINALIZE_SIZE.store(size, Ordering::SeqCst);
    let bytes = unsafe { core::slice::from_raw_parts(data.cast::<u8>(), size) };
    let sum: usize = bytes.iter().map(|byte| usize::from(*byte)).sum();
    UD_FINALIZE_SUM.store(sum, Ordering::SeqCst);
}

unsafe extern "C" fn trace_userdata(state: *mut ElaraState, data: *mut c_void) {
    UD_TRACE_COUNT.fetch_add(1, Ordering::SeqCst);
    // SAFETY: `data` points to the ChildPayload stored in the userdata payload.
    let child = unsafe { (*(data as *const ChildPayload)).child };
    UD_TRACE_CHILD.store(child.0, Ordering::SeqCst);
    elara::elara_gc_mark(state, child);
}

#[test]
fn ffi_userdata_checks_tags_and_runs_finalizers_and_trace_marking() {
    let state = elara::elara_open();
    assert!(!state.is_null());

    let trace_desc = ElaraUserdataDesc {
        type_name: c"TraceBox".as_ptr(),
        type_tag: 0x11,
        finalize: None,
        trace: Some(trace_userdata),
    };
    let mut trace_value = Value::NIL;
    let trace_payload = elara::elara_new_userdata(
        state,
        size_of::<ChildPayload>(),
        &trace_desc,
        &mut trace_value,
    );
    assert!(!trace_payload.is_null());
    assert!(elara::elara_is_userdata(state, trace_value));
    assert_eq!(elara::elara_userdata(state, trace_value), trace_payload);
    assert_eq!(
        elara::elara_check_userdata(state, trace_value, 0x11),
        trace_payload
    );
    assert!(elara::elara_check_userdata(state, trace_value, 0x22).is_null());
    let initial_bytes = unsafe {
        core::slice::from_raw_parts(trace_payload.cast::<u8>(), size_of::<ChildPayload>())
    };
    assert!(initial_bytes.iter().all(|byte| *byte == 0));

    let child = elara::elara_new_array(state, 1);
    let element = elara::elara_val_int(state, 99);
    assert_eq!(
        elara::elara_array_push(state, child, element),
        FfiStatus::Ok
    );
    // SAFETY: `trace_payload` points to a payload of `size_of::<ChildPayload>()` zeroed bytes.
    unsafe {
        (trace_payload as *mut ChildPayload).write(ChildPayload { child });
    }
    elara::elara_gc_push_root(state, trace_value);
    UD_TRACE_COUNT.store(0, Ordering::SeqCst);
    UD_TRACE_CHILD.store(0, Ordering::SeqCst);
    elara::elara_gc_collect(state);
    assert!(UD_TRACE_COUNT.load(Ordering::SeqCst) > 0);
    assert_eq!(UD_TRACE_CHILD.load(Ordering::SeqCst), child.0);
    let mut got = Value::NIL;
    assert_eq!(
        elara::elara_array_get(state, child, 0, &mut got),
        FfiStatus::Ok
    );
    assert_eq!(got, element);
    elara::elara_gc_pop_roots(state, 1);
    elara::elara_gc_collect(state);

    UD_FINALIZE_COUNT.store(0, Ordering::SeqCst);
    UD_FINALIZE_SIZE.store(0, Ordering::SeqCst);
    UD_FINALIZE_SUM.store(0, Ordering::SeqCst);
    let final_desc = ElaraUserdataDesc {
        type_name: c"FinalBox".as_ptr(),
        type_tag: 0x22,
        finalize: Some(finalize_userdata),
        trace: None,
    };
    let mut final_value = Value::NIL;
    let final_payload = elara::elara_new_userdata(state, 8, &final_desc, &mut final_value);
    assert!(!final_payload.is_null());
    assert_eq!(
        elara::elara_check_userdata(state, final_value, 0x22),
        final_payload
    );
    // SAFETY: `final_payload` points to an 8-byte payload.
    unsafe {
        let bytes = core::slice::from_raw_parts_mut(final_payload.cast::<u8>(), 8);
        bytes.copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
    }
    elara::elara_gc_collect(state);
    assert_eq!(UD_FINALIZE_COUNT.load(Ordering::SeqCst), 1);
    assert_eq!(UD_FINALIZE_SIZE.load(Ordering::SeqCst), 8);
    assert_eq!(UD_FINALIZE_SUM.load(Ordering::SeqCst), 36);
    elara::elara_gc_collect(state);
    assert_eq!(UD_FINALIZE_COUNT.load(Ordering::SeqCst), 1);

    let mut plain_value = Value::NIL;
    let plain_payload = elara::elara_new_userdata(state, 0, null(), &mut plain_value);
    assert!(!plain_payload.is_null());
    assert!(elara::elara_is_userdata(state, plain_value));
    assert_eq!(
        elara::elara_check_userdata(state, plain_value, 0),
        plain_payload
    );
    assert_eq!(elara::elara_userdata(state, plain_value), plain_payload);
    assert!(elara::elara_check_userdata(state, Value::NIL, 0).is_null());
    elara::elara_gc_collect(state);

    elara::elara_set_pause_budget(state, 321);
    assert_eq!(elara::elara_get_pause_budget(state), 321);
    elara::elara_set_gas_limit(state, 5000);
    assert_eq!(elara::elara_get_gas_remaining(state), 5000);
    elara::elara_set_gas_limit(state, 0);
    assert_eq!(elara::elara_get_gas_remaining(state), 0);

    let live = elara::elara_new_array(state, 8);
    elara::elara_gc_push_root(state, live);
    elara::elara_gc_mark(state, live);
    elara::elara_gc_collect(state);
    assert!(elara::elara_get_bytes_allocated(state) > 0);
    let mut steps = 0usize;
    loop {
        let running = elara::elara_gc_step(state, 0);
        steps += 1;
        if !running {
            break;
        }
        assert!(steps < 10_000);
    }
    assert!(steps > 0);
    elara::elara_gc_pop_roots(state, 999);

    let current = elara::elara_get_bytes_allocated(state);
    elara::elara_set_mem_limit(state, current.saturating_sub(1));
    assert_eq!(elara::elara_get_bytes_allocated(state), current);
    elara::elara_gc_push_root(state, live);
    assert!(elara::elara_new_array(state, 64).is_nil());
    elara::elara_set_mem_limit(state, 0);
    elara::elara_gc_pop_roots(state, 1);
    elara::elara_gc_collect(state);
    elara::elara_close(state);
}

#[test]
fn ffi_eval_call_resume_and_parse_preserve_values_across_gc_roots() {
    let state = elara::elara_open();
    assert!(!state.is_null());

    let name = CString::new("ffi_module").unwrap();
    let source = CString::new("export const ANSWER = 7\n").unwrap();
    let mut bytecode: *mut u8 = null_mut();
    let mut bytecode_len = 0usize;
    assert_eq!(
        elara::elara_compile_to_bytecode(
            state,
            name.as_ptr(),
            source.as_ptr(),
            &mut bytecode,
            &mut bytecode_len,
        ),
        FfiStatus::Ok
    );
    assert!(!bytecode.is_null());
    assert!(bytecode_len > 0);
    let mut loaded = Value::NIL;
    assert_eq!(
        elara::elara_load_bytecode(state, bytecode, bytecode_len, &mut loaded),
        FfiStatus::Ok
    );
    assert!(elara::elara_is_function(state, loaded));
    let bytes_with_buffer = elara::elara_get_bytes_allocated(state);
    elara::elara_free_buffer(state, bytecode, bytecode_len);
    assert!(elara::elara_get_bytes_allocated(state) < bytes_with_buffer);

    let key = elara::elara_val_string(state, b"ANSWER".as_ptr().cast(), 6);
    let mut exported = Value::NIL;
    assert_eq!(
        elara::elara_call(state, loaded, null(), 0, &mut exported),
        FfiStatus::Ok
    );
    assert!(elara::elara_is_table(state, exported));
    let mut answer = Value::NIL;
    assert_eq!(
        elara::elara_table_get(state, exported, key, &mut answer),
        FfiStatus::Ok
    );
    assert_eq!(answer.to_i64(), Some(7));

    let eval_name = CString::new("eval_module").unwrap();
    let eval_source = CString::new("export fn value() { return 42 }\n").unwrap();
    let mut eval_exports = Value::NIL;
    assert_eq!(
        elara::elara_eval(
            state,
            eval_name.as_ptr(),
            eval_source.as_ptr(),
            &mut eval_exports,
        ),
        FfiStatus::Ok
    );
    let value_key = elara::elara_val_string(state, b"value".as_ptr().cast(), 5);
    let mut callable = Value::NIL;
    assert_eq!(
        elara::elara_table_get(state, eval_exports, value_key, &mut callable),
        FfiStatus::Ok
    );
    assert!(elara::elara_is_function(state, callable));
    let mut call_result = Value::NIL;
    assert_eq!(
        elara::elara_call(state, callable, null(), 0, &mut call_result),
        FfiStatus::Ok,
        "{}",
        unsafe { (*state).last_error_message() }
    );
    assert_eq!(call_result.to_i64(), Some(42));

    let bad_source = CString::new("return 1\n").unwrap();
    let mut bad_result = Value::NIL;
    assert_eq!(
        elara::elara_eval(
            state,
            eval_name.as_ptr(),
            bad_source.as_ptr(),
            &mut bad_result,
        ),
        FfiStatus::ErrSyntax
    );

    let (yield_closure, _proto) = {
        // SAFETY: `state` was returned by `elara_open` and remains open.
        let state_ref = unsafe { &mut *state };
        let mut context = ProtoContext::new(
            &mut state_ref.alloc,
            &mut state_ref.all_objects,
            &mut state_ref.pool,
            state_ref.gc_color,
        );
        let mut builder = ProtoBuilder::new("yield_fn");
        builder.max_stack_size = 4;
        builder.emit(Instruction::make_asbx(OP_LOADI, 0, 123), 1);
        builder.emit(Instruction::make_abc(OP_YIELD, 0, 1, 0), 1);
        builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 1);
        let proto = builder.build(&mut context).expect("yield proto");
        let closure = unsafe {
            ObjClosure::allocate(
                &mut state_ref.alloc,
                &mut state_ref.all_objects,
                state_ref.gc_color,
                proto,
            )
        }
        .expect("yield closure");
        (
            Value::from_obj(
                NonNull::new(closure.cast::<GcHeader>()).unwrap(),
                ObjType::Closure,
            ),
            proto,
        )
    };
    let mut yielded = Value::NIL;
    assert_eq!(
        elara::elara_call(state, yield_closure, null(), 0, &mut yielded),
        FfiStatus::Yield
    );
    assert_eq!(yielded.to_i64(), Some(123));
    let root_fiber = elara::elara_current_fiber(state);
    assert!(elara::elara_is_fiber(state, root_fiber));
    let resume_value = elara::elara_val_int(state, 456);
    let resume_args = [resume_value];
    let mut resumed = Value::NIL;
    assert_eq!(
        elara::elara_resume(state, root_fiber, resume_args.as_ptr(), 1, &mut resumed,),
        FfiStatus::Ok
    );
    assert_eq!(resumed.to_i64(), Some(456));
    assert_eq!(
        elara::elara_resume(state, root_fiber, null(), 0, &mut resumed),
        FfiStatus::ErrRuntime
    );
    assert_eq!(
        elara::elara_resume(state, Value::NIL, null(), 0, &mut resumed),
        FfiStatus::ErrRuntime
    );

    let content = [b'k'; 96];
    let rooted = elara::elara_val_string(state, content.as_ptr().cast(), content.len());
    elara::elara_gc_push_root(state, rooted);
    for _ in 0..8 {
        let _temporary = elara::elara_val_string(state, content.as_ptr().cast(), content.len());
    }
    let bytes_with_root = elara::elara_get_bytes_allocated(state);
    elara::elara_gc_collect(state);
    let mut len = 0usize;
    let rendered = elara::elara_to_string(state, rooted, &mut len);
    assert!(!rendered.is_null());
    let bytes = unsafe { core::slice::from_raw_parts(rendered.cast::<u8>(), len) };
    assert_eq!(bytes, content);
    elara::elara_gc_pop_roots(state, 1);
    elara::elara_gc_collect(state);
    assert!(elara::elara_get_bytes_allocated(state) < bytes_with_root);

    let arg_text = CString::new("arg-one").unwrap();
    let mut argv = [arg_text.as_ptr() as *mut c_char];
    elara::elara_set_args(state, 1, argv.as_mut_ptr());
    // SAFETY: `state` was returned by `elara_open` and remains open.
    assert_eq!(
        unsafe { (*state).args.clone() },
        vec!["arg-one".to_string()]
    );
    let directory = CString::new("/tmp/elara-libs").unwrap();
    assert_eq!(
        elara::elara_add_module_search_dir(state, directory.as_ptr()),
        FfiStatus::Ok
    );
    assert_eq!(
        elara::elara_add_module_search_dir(state, null()),
        FfiStatus::ErrModule
    );
    elara::elara_set_module_anchor(state, directory.as_ptr());
    elara::elara_set_module_loader(state, None, null_mut());
    elara::elara_close(state);
}

static HOOK_CALLS: AtomicUsize = AtomicUsize::new(0);
static HOOK_LINES: AtomicUsize = AtomicUsize::new(0);
static HOOK_RETS: AtomicUsize = AtomicUsize::new(0);
static HOOK_COUNTS: AtomicUsize = AtomicUsize::new(0);
static HOOK_UD: AtomicUsize = AtomicUsize::new(0);
static HOOK_FRAME_OK: AtomicBool = AtomicBool::new(false);
static HOOK_FRAME_LINE: AtomicUsize = AtomicUsize::new(0);
static HOOK_NUM_PARAMS: AtomicUsize = AtomicUsize::new(0);
static HOOK_NUM_LOCALS: AtomicUsize = AtomicUsize::new(0);
static HOOK_SOURCE_OK: AtomicBool = AtomicBool::new(false);
static HOOK_LOCAL_OK: AtomicBool = AtomicBool::new(false);
static HOOK_INITIAL_LOCAL: AtomicU64 = AtomicU64::new(0);
static HOOK_DAP_JSON: Mutex<String> = Mutex::new(String::new());

unsafe extern "C" fn debug_hook(
    state: *mut ElaraState,
    event: *const ElaraDebugEvent,
    ud: *mut c_void,
) {
    // SAFETY: The VM passes a valid event pointer.
    let event = unsafe { &*event };
    HOOK_UD.store(ud as usize, Ordering::SeqCst);
    match event.event {
        ELARA_HOOK_CALL => {
            HOOK_CALLS.fetch_add(1, Ordering::SeqCst);
        }
        ELARA_HOOK_LINE => {
            HOOK_LINES.fetch_add(1, Ordering::SeqCst);
        }
        ELARA_HOOK_RET => {
            HOOK_RETS.fetch_add(1, Ordering::SeqCst);
        }
        ELARA_HOOK_COUNT => {
            HOOK_COUNTS.fetch_add(1, Ordering::SeqCst);
        }
        _ => {}
    }
    if event.event == ELARA_HOOK_CALL || event.event == ELARA_HOOK_LINE {
        let mut frame = ElaraFrameInfo {
            source_name: null(),
            line: 0,
            num_params: 0,
            num_locals: 0,
            is_tail_call: 0,
            is_native: 0,
        };
        if elara::elara_debug_get_frame(state, 0, &mut frame) {
            HOOK_FRAME_OK.store(true, Ordering::SeqCst);
            HOOK_FRAME_LINE.store(frame.line as usize, Ordering::SeqCst);
            HOOK_NUM_PARAMS.store(frame.num_params as usize, Ordering::SeqCst);
            HOOK_NUM_LOCALS.store(frame.num_locals as usize, Ordering::SeqCst);
            if !frame.source_name.is_null() {
                let source = unsafe { CStr::from_ptr(frame.source_name) };
                HOOK_SOURCE_OK.store(source.to_bytes() == b"hook.ela", Ordering::SeqCst);
            }
        }
        let mut local = Value::NIL;
        if elara::elara_debug_get_local(state, 0, 0, &mut local) {
            HOOK_LOCAL_OK.store(true, Ordering::SeqCst);
            if event.event == ELARA_HOOK_CALL {
                HOOK_INITIAL_LOCAL.store(local.0, Ordering::SeqCst);
            }
        }
        let replacement = elara::elara_val_int(state, 42);
        let _ = elara::elara_debug_set_local(state, 0, 0, replacement);
        let mut buf: *mut u8 = null_mut();
        let mut len = 0usize;
        if elara::elara_get_dap_snapshot(state, &mut buf, &mut len) == FfiStatus::Ok
            && !buf.is_null()
        {
            // SAFETY: The snapshot allocated `len` readable bytes.
            let bytes = unsafe { core::slice::from_raw_parts(buf, len) };
            if let Ok(mut json) = HOOK_DAP_JSON.lock() {
                *json = String::from_utf8_lossy(bytes).into_owned();
            }
            elara::elara_free_buffer(state, buf, len);
        }
    }
}

#[test]
fn ffi_error_trace_and_dap_snapshot_functions_return_expected_data() {
    let state = elara::elara_open();
    assert!(!state.is_null());

    let hooked = {
        // SAFETY: `state` was returned by `elara_open` and remains open.
        let state_ref = unsafe { &mut *state };
        let mut context = ProtoContext::new(
            &mut state_ref.alloc,
            &mut state_ref.all_objects,
            &mut state_ref.pool,
            state_ref.gc_color,
        );
        let mut builder = ProtoBuilder::new("hooked");
        builder.source_name = "hook.ela".to_string();
        builder.num_params = 1;
        builder.max_stack_size = 8;
        builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 1);
        let proto = builder.build(&mut context).expect("hook proto");
        let closure = unsafe {
            ObjClosure::allocate(
                &mut state_ref.alloc,
                &mut state_ref.all_objects,
                state_ref.gc_color,
                proto,
            )
        }
        .expect("hook closure");
        Value::from_obj(
            NonNull::new(closure.cast::<GcHeader>()).unwrap(),
            ObjType::Closure,
        )
    };
    HOOK_CALLS.store(0, Ordering::SeqCst);
    HOOK_LINES.store(0, Ordering::SeqCst);
    HOOK_RETS.store(0, Ordering::SeqCst);
    HOOK_COUNTS.store(0, Ordering::SeqCst);
    HOOK_FRAME_OK.store(false, Ordering::SeqCst);
    HOOK_SOURCE_OK.store(false, Ordering::SeqCst);
    HOOK_LOCAL_OK.store(false, Ordering::SeqCst);
    HOOK_INITIAL_LOCAL.store(0, Ordering::SeqCst);
    if let Ok(mut json) = HOOK_DAP_JSON.lock() {
        json.clear();
    }
    let sentinel = 0x5678usize as *mut c_void;
    elara::elara_set_hook(
        state,
        Some(debug_hook),
        sentinel,
        ELARA_HOOK_CALL | ELARA_HOOK_RET | ELARA_HOOK_LINE | ELARA_HOOK_COUNT,
        1,
    );
    let argument = elara::elara_val_int(state, 5);
    let args = [argument];
    let mut called = Value::NIL;
    assert_eq!(
        elara::elara_call(state, hooked, args.as_ptr(), 1, &mut called),
        FfiStatus::Ok
    );
    assert_eq!(called.to_i64(), Some(42));
    assert!(HOOK_CALLS.load(Ordering::SeqCst) > 0);
    assert!(HOOK_LINES.load(Ordering::SeqCst) > 0);
    assert!(HOOK_RETS.load(Ordering::SeqCst) > 0);
    assert!(HOOK_COUNTS.load(Ordering::SeqCst) > 0);
    assert_eq!(HOOK_UD.load(Ordering::SeqCst), sentinel as usize);
    assert!(HOOK_FRAME_OK.load(Ordering::SeqCst));
    assert!(HOOK_SOURCE_OK.load(Ordering::SeqCst));
    assert_eq!(HOOK_NUM_PARAMS.load(Ordering::SeqCst), 1);
    assert_eq!(HOOK_NUM_LOCALS.load(Ordering::SeqCst), 8);
    assert!(HOOK_LOCAL_OK.load(Ordering::SeqCst));
    assert_eq!(HOOK_INITIAL_LOCAL.load(Ordering::SeqCst), argument.0);
    let dap = HOOK_DAP_JSON.lock().unwrap().clone();
    assert!(dap.contains("\"stackFrames\""));
    assert!(dap.contains("\"scopes\""));
    assert!(dap.contains("\"hooked\""));
    assert!(dap.contains("hook.ela"));
    assert!(dap.contains("\"R0\""));
    assert!(dap.contains("\"42\""));

    elara::elara_set_hook(state, None, null_mut(), 0, 0);
    HOOK_CALLS.store(0, Ordering::SeqCst);
    HOOK_LINES.store(0, Ordering::SeqCst);
    HOOK_RETS.store(0, Ordering::SeqCst);
    let mut called_again = Value::NIL;
    assert_eq!(
        elara::elara_call(state, hooked, args.as_ptr(), 1, &mut called_again),
        FfiStatus::Ok
    );
    assert_eq!(called_again.to_i64(), Some(5));
    assert_eq!(HOOK_CALLS.load(Ordering::SeqCst), 0);
    assert_eq!(HOOK_LINES.load(Ordering::SeqCst), 0);

    elara::elara_set_profiler(state, true);
    // SAFETY: `state` was returned by `elara_open` and remains open.
    assert!(unsafe { (*state).debug.profiler_enabled });
    let mut profiled = Value::NIL;
    assert_eq!(
        elara::elara_call(state, hooked, args.as_ptr(), 1, &mut profiled),
        FfiStatus::Ok
    );
    let profiled_state = unsafe { &*state };
    assert!(
        profiled_state
            .debug
            .fn_counters
            .iter()
            .any(|counter| counter.calls > 0)
    );
    elara::elara_set_profiler(state, false);
    assert!(!unsafe { (*state).debug.profiler_enabled });

    let failing = {
        // SAFETY: `state` was returned by `elara_open` and remains open.
        let state_ref = unsafe { &mut *state };
        let mut context = ProtoContext::new(
            &mut state_ref.alloc,
            &mut state_ref.all_objects,
            &mut state_ref.pool,
            state_ref.gc_color,
        );
        let mut builder = ProtoBuilder::new("fail_fn");
        builder.source_name = "trace.ela".to_string();
        builder.max_stack_size = 4;
        builder.emit(Instruction::make_abc(OP_LOADNIL, 0, 1, 0), 1);
        builder.emit(Instruction::make_abc(OP_CALL, 0, 1, 0), 2);
        builder.emit(Instruction::make_abc(OP_RETURN, 0, 0, 0), 3);
        let proto = builder.build(&mut context).expect("failing proto");
        let closure = unsafe {
            ObjClosure::allocate(
                &mut state_ref.alloc,
                &mut state_ref.all_objects,
                state_ref.gc_color,
                proto,
            )
        }
        .expect("failing closure");
        Value::from_obj(
            NonNull::new(closure.cast::<GcHeader>()).unwrap(),
            ObjType::Closure,
        )
    };
    let mut failed = Value::NIL;
    assert_eq!(
        elara::elara_call(state, failing, null(), 0, &mut failed),
        FfiStatus::ErrRuntime
    );
    assert_eq!(elara::elara_last_status(state), FfiStatus::ErrRuntime);
    let last_error = unsafe { CStr::from_ptr(elara::elara_last_error(state)) };
    assert!(
        last_error
            .to_string_lossy()
            .contains("Attempt to call a non-function value")
    );
    let total = elara::elara_get_trace(state, null_mut(), 0);
    assert!(total >= 1);
    let empty_entry = ElaraTraceEntry {
        source_name: null(),
        fn_name: null(),
        line: 0,
        pc: 0,
        is_native: 0,
        omitted_tail_calls: 0,
    };
    let mut entries = [empty_entry; 4];
    let returned = elara::elara_get_trace(state, entries.as_mut_ptr(), entries.len() as u16);
    assert_eq!(returned, total);
    let source = unsafe { CStr::from_ptr(entries[0].source_name) };
    let function = unsafe { CStr::from_ptr(entries[0].fn_name) };
    assert_eq!(source.to_bytes(), b"trace.ela");
    assert_eq!(function.to_bytes(), b"fail_fn");
    assert_eq!(entries[0].line, 2);
    assert_eq!(entries[0].is_native, 0);
    assert_eq!(
        elara::elara_get_trace(state, entries.as_mut_ptr(), 0),
        total
    );

    let mut snapshot_buf: *mut u8 = null_mut();
    let mut snapshot_len = 0usize;
    assert_eq!(
        elara::elara_get_dap_snapshot(state, &mut snapshot_buf, &mut snapshot_len),
        FfiStatus::Ok
    );
    assert!(!snapshot_buf.is_null());
    let snapshot = unsafe { core::slice::from_raw_parts(snapshot_buf, snapshot_len) };
    let snapshot_text = String::from_utf8_lossy(snapshot);
    assert!(snapshot_text.contains("\"stackFrames\""));
    assert!(snapshot_text.contains("\"scopes\""));
    let bytes_before_free = elara::elara_get_bytes_allocated(state);
    elara::elara_free_buffer(state, snapshot_buf, snapshot_len);
    assert!(elara::elara_get_bytes_allocated(state) < bytes_before_free);

    let bad_name = CString::new("bad").unwrap();
    let bad_source = CString::new("return 1\n").unwrap();
    let mut bad_value = Value::NIL;
    assert_eq!(
        elara::elara_eval(
            state,
            bad_name.as_ptr(),
            bad_source.as_ptr(),
            &mut bad_value,
        ),
        FfiStatus::ErrSyntax
    );
    assert_eq!(elara::elara_last_status(state), FfiStatus::ErrSyntax);
    let compile_error = unsafe { CStr::from_ptr(elara::elara_last_error(state)) };
    assert!(
        compile_error
            .to_string_lossy()
            .contains("return outside function")
    );
    assert_eq!(elara::elara_get_trace(state, null_mut(), 0), 0);

    assert_eq!(elara::elara_last_status(null()), FfiStatus::Ok);
    assert_eq!(
        unsafe { CStr::from_ptr(elara::elara_last_error(null())) }.to_bytes(),
        b""
    );
    assert_eq!(elara::elara_get_trace(null_mut(), null_mut(), 0), 0);
    assert!(!elara::elara_debug_get_frame(state, 0, null_mut()));
    assert!(!elara::elara_debug_get_local(state, 0, 0, null_mut()));
    assert!(!elara::elara_debug_set_local(state, 0, 0, Value::NIL));
    elara::elara_close(state);
}

#[test]
fn gas_exhaustion_terminates_infinite_loops_and_tail_calls_with_err_gas() {
    let state = elara::elara_open();
    assert!(!state.is_null());

    let mut spin_builder = ProtoBuilder::new("spin");
    spin_builder.max_stack_size = 1;
    spin_builder.emit(Instruction::make_sj(OP_JMP, -1), 1);
    let spin = build_test_closure(state, spin_builder);

    let mut loop_builder = ProtoBuilder::new("loop");
    loop_builder.max_stack_size = 6;
    let loop_instructions = [
        Instruction::make_asbx(OP_LOADI, 0, 0),
        Instruction::make_asbx(OP_LOADI, 1, 10),
        Instruction::make_asbx(OP_LOADI, 2, 1),
        Instruction::make_asbx(OP_LOADI, 3, 0),
        Instruction::make_asbx(OP_LOADI, 4, 0),
        Instruction::make_asbx(OP_FORPREP, 0, 2),
        Instruction::make_abc(OP_ADD, 4, 4, 0),
        Instruction::make_asbx(OP_FORLOOP, 0, -2),
        Instruction::make_abc(OP_RETURN, 4, 1, 0),
    ];
    for instruction in loop_instructions {
        loop_builder.emit(instruction, 1);
    }
    let looped = build_test_closure(state, loop_builder);

    let mut tail_builder = ProtoBuilder::new("tail");
    tail_builder.num_params = 1;
    tail_builder.max_stack_size = 4;
    tail_builder.emit(Instruction::make_abc(OP_MOVE, 1, 0, 0), 1);
    tail_builder.emit(Instruction::make_abc(OP_TAILCALL, 0, 2, 0), 1);
    tail_builder.emit(Instruction::make_abc(OP_RETURN, 0, 0, 0), 1);
    let tail = build_test_closure(state, tail_builder);

    let mut ok_builder = ProtoBuilder::new("ok");
    ok_builder.max_stack_size = 2;
    ok_builder.emit(Instruction::make_asbx(OP_LOADI, 0, 9), 1);
    ok_builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 1);
    let ok = build_test_closure(state, ok_builder);

    let mut result = Value::NIL;
    elara::elara_set_gas_limit(state, 5);
    assert_eq!(
        elara::elara_call(state, spin, null(), 0, &mut result),
        FfiStatus::ErrGas
    );
    assert_eq!(elara::elara_last_status(state), FfiStatus::ErrGas);
    assert_eq!(
        unsafe { CStr::from_ptr(elara::elara_last_error(state)) }.to_bytes(),
        b"Execution gas limit exhausted"
    );
    assert_eq!(elara::elara_get_gas_remaining(state), 0);

    elara::elara_set_gas_limit(state, 3);
    assert_eq!(
        elara::elara_call(state, looped, null(), 0, &mut result),
        FfiStatus::ErrGas
    );
    assert_eq!(elara::elara_get_gas_remaining(state), 0);

    elara::elara_set_gas_limit(state, 5);
    let tail_args = [tail];
    assert_eq!(
        elara::elara_call(state, tail, tail_args.as_ptr(), 1, &mut result),
        FfiStatus::ErrGas
    );
    assert_eq!(elara::elara_get_gas_remaining(state), 0);
    assert!(elara::elara_get_trace(state, null_mut(), 0) >= 1);

    elara::elara_set_gas_limit(state, 0);
    assert_eq!(
        elara::elara_call(state, ok, null(), 0, &mut result),
        FfiStatus::Ok
    );
    assert_eq!(result.to_i64(), Some(9));
    {
        // SAFETY: `state` was returned by `elara_open` and remains open.
        let state_ref = unsafe { &mut *state };
        let mut context = SysContext::new(
            &mut state_ref.alloc,
            &mut state_ref.all_objects,
            &mut state_ref.pool,
            state_ref.gc_color,
        );
        context.gas_limit = 100;
        context.gas_remaining = 37;
        let sys = SysModule::new();
        assert_eq!(
            sys.gas_remaining(&mut context, &[])
                .expect("gas remaining")
                .to_i64(),
            Some(37)
        );
        context.gas_limit = 0;
        context.gas_remaining = 0;
        assert_eq!(
            sys.gas_remaining(&mut context, &[])
                .expect("unlimited gas")
                .to_i64(),
            Some(-1)
        );
    }
    elara::elara_close(state);
}

#[test]
fn gas_exhaustion_bypasses_pcall_and_skips_defer_hooks() {
    let state = elara::elara_open();
    assert!(!state.is_null());

    let mut spin_builder = ProtoBuilder::new("spin");
    spin_builder.max_stack_size = 1;
    spin_builder.emit(Instruction::make_sj(OP_JMP, -1), 1);
    let spin = build_test_closure(state, spin_builder);

    let mut pcall_builder = ProtoBuilder::new("pcall_wrapper");
    pcall_builder.num_params = 1;
    pcall_builder.max_stack_size = 2;
    pcall_builder.emit(Instruction::make_abc(OP_PCALL, 0, 1, 0), 1);
    pcall_builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 1);
    let pcall = build_test_closure(state, pcall_builder);

    let pcall_args = [spin];
    let mut result = Value::NIL;
    elara::elara_set_gas_limit(state, 4);
    assert_eq!(
        elara::elara_call(state, pcall, pcall_args.as_ptr(), 1, &mut result),
        FfiStatus::ErrGas
    );
    assert_eq!(elara::elara_last_status(state), FfiStatus::ErrGas);
    assert_eq!(
        unsafe { CStr::from_ptr(elara::elara_last_error(state)) }.to_bytes(),
        b"Execution gas limit exhausted"
    );

    let mut block_header = GcHeader::new(ObjType::Closure, 0);
    let block = Value::from_obj(
        NonNull::new(&raw mut block_header).expect("non-null"),
        ObjType::Closure,
    );
    let mut calls = 0usize;
    let mut invoke = |_: Value, _: &[Value]| -> Result<Value, DeferFailure> {
        calls += 1;
        Ok(Value::NIL)
    };
    let mut runtime = DeferRuntime::new();
    runtime.enter_frame();
    runtime.push_block(block);
    runtime.enter_scope();
    runtime.push_block(block);
    let failure = DeferFailure::new(
        ElaraStatus::ErrGas,
        "Execution gas limit exhausted",
        Value::NIL,
    );
    let returned = runtime
        .unwind_to_host(failure.clone(), &mut invoke)
        .expect_err("gas limit bypasses defers");
    assert_eq!(returned, failure);
    assert_eq!(calls, 0);
    assert_eq!(runtime.frame_depth(), 0);
    assert_eq!(runtime.scope_depth(), 0);

    elara::elara_close(state);
}

#[test]
fn mem_limit_triggers_emergency_gc_then_err_oom_gracefully() {
    let state = elara::elara_open();
    assert!(!state.is_null());

    let mut garbage = Vec::new();
    for _ in 0..16 {
        let array = elara::elara_new_array(state, 16);
        assert!(!array.is_nil());
        garbage.push(array);
    }
    let garbage_bytes = elara::elara_get_bytes_allocated(state);

    let mut active_builder = ProtoBuilder::new("allocate_two");
    active_builder.max_stack_size = 4;
    active_builder.emit(
        Instruction::make_abc(elara::compiler::OP_NEWARRAY, 0, 16, 0),
        1,
    );
    active_builder.emit(
        Instruction::make_abc(elara::compiler::OP_NEWARRAY, 1, 16, 0),
        2,
    );
    active_builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 3);
    let allocate_two = build_test_closure(state, active_builder);

    elara::elara_set_mem_limit(state, garbage_bytes + 200);
    let mut allocated = Value::NIL;
    assert_eq!(
        elara::elara_call(state, allocate_two, null(), 0, &mut allocated),
        FfiStatus::Ok
    );
    assert!(elara::elara_is_array(state, allocated));
    assert_eq!(elara::elara_array_len(state, allocated), 0);
    assert!(elara::elara_get_bytes_allocated(state) < garbage_bytes + 200);

    let rooted = elara::elara_new_array(state, 64);
    assert!(!rooted.is_nil());
    elara::elara_gc_push_root(state, rooted);
    let mut child_builder = ProtoBuilder::new("allocate_child");
    child_builder.max_stack_size = 2;
    child_builder.emit(
        Instruction::make_abc(elara::compiler::OP_NEWARRAY, 0, 32, 0),
        1,
    );
    child_builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 2);
    let allocate_child = build_test_closure(state, child_builder);
    let mut pcall_builder = ProtoBuilder::new("oom_pcall_wrapper");
    pcall_builder.num_params = 1;
    pcall_builder.max_stack_size = 2;
    pcall_builder.emit(Instruction::make_abc(OP_PCALL, 0, 1, 0), 1);
    pcall_builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 2);
    let oom_wrapper = build_test_closure(state, pcall_builder);
    elara::elara_gc_push_root(state, allocate_child);
    elara::elara_gc_push_root(state, oom_wrapper);

    elara::elara_gc_collect(state);
    let tight_limit = elara::elara_get_bytes_allocated(state);
    elara::elara_set_mem_limit(state, tight_limit);
    assert_eq!(elara::elara_get_bytes_allocated(state), tight_limit);
    let mut failed = Value::NIL;
    let child_args = [allocate_child];
    let oom_status = elara::elara_call(state, oom_wrapper, child_args.as_ptr(), 1, &mut failed);
    assert_eq!(oom_status, FfiStatus::ErrOom, "{}", unsafe {
        (*state).last_error_message()
    });
    assert_eq!(elara::elara_last_status(state), FfiStatus::ErrOom);
    assert_eq!(
        unsafe { CStr::from_ptr(elara::elara_last_error(state)) }.to_bytes(),
        b"Out of memory"
    );
    assert!(failed.is_nil());
    assert!(elara::elara_get_trace(state, null_mut(), 0) >= 1);
    assert!(elara::elara_get_bytes_allocated(state) <= tight_limit);
    assert!(elara::elara_new_array(state, 64).is_nil());
    assert_eq!(elara::elara_last_status(state), FfiStatus::ErrOom);

    elara::elara_set_mem_limit(state, 0);
    let mut ok_builder = ProtoBuilder::new("recovered");
    ok_builder.max_stack_size = 2;
    ok_builder.emit(Instruction::make_asbx(OP_LOADI, 0, 11), 1);
    ok_builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 2);
    let recovered = build_test_closure(state, ok_builder);
    let mut result = Value::NIL;
    assert_eq!(
        elara::elara_call(state, recovered, null(), 0, &mut result),
        FfiStatus::Ok
    );
    assert_eq!(result.to_i64(), Some(11));
    assert!(!elara::elara_new_array(state, 8).is_nil());
    elara::elara_gc_collect(state);
    elara::elara_close(state);
}

#[test]
fn capability_bits_block_modules_print_env_args_and_so_loading_with_exact_messages() {
    assert_eq!(ELARA_CAP_MATH, 1 << 0);
    assert_eq!(ELARA_CAP_STRING, 1 << 1);
    assert_eq!(ELARA_CAP_TABLE, 1 << 2);
    assert_eq!(ELARA_CAP_BIT, 1 << 3);
    assert_eq!(ELARA_CAP_SYS_ENV, 1 << 4);
    assert_eq!(ELARA_CAP_STDIO, 1 << 5);
    assert_eq!(ELARA_CAP_NATIVE, 1 << 6);
    assert_eq!(ELARA_CAP_SAFE_DEFAULT, 0x0F);
    assert_eq!(ELARA_CAP_SANDBOX, ELARA_CAP_SAFE_DEFAULT | ELARA_CAP_STDIO);
    assert_eq!(ELARA_CAP_SANDBOX & ELARA_CAP_SYS_ENV, 0);
    assert_eq!(ELARA_CAP_SANDBOX & ELARA_CAP_NATIVE, 0);
    assert_eq!(
        ELARA_CAP_EMBEDDED_DEFAULT,
        ELARA_CAP_SANDBOX | ELARA_CAP_SYS_ENV
    );
    assert_eq!(ELARA_CAP_EMBEDDED_DEFAULT & ELARA_CAP_NATIVE, 0);
    assert_eq!(ELARA_CAP_CLI_DEFAULT, ELARA_CAP_ALL);
    assert_eq!(
        elara::elara_default_config().capabilities,
        ELARA_CAP_EMBEDDED_DEFAULT
    );

    stdlib_cases::prelude::prelude_bindings_are_auto_available_shadowable_and_print_respects_capability();
    stdlib_cases::sys_env::sys_env_and_args_require_sys_env_capability_with_exact_messages();

    let module_name = CString::new("caps").unwrap();
    let mut config = elara::elara_default_config();
    config.capabilities = 0;
    let state = elara::elara_open_with_config(&config);
    assert!(!state.is_null());
    for key in ["math", "string", "array", "table", "bit"] {
        let source = CString::new(format!("import \"{key}\" as m\n")).unwrap();
        let mut result = Value::NIL;
        assert_eq!(
            elara::elara_eval(state, module_name.as_ptr(), source.as_ptr(), &mut result),
            FfiStatus::ErrModule
        );
        let error = unsafe { CStr::from_ptr(elara::elara_last_error(state)) }
            .to_string_lossy()
            .into_owned();
        assert_eq!(
            error,
            format!("Module '{key}' is disabled by sandbox capabilities")
        );
    }
    elara::elara_close(state);

    let directory = std::env::temp_dir().join(format!("elara_ffi_sandbox_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("native_only.so"), b"not an ELF").unwrap();
    std::fs::write(directory.join("script_only.ela"), b"export const X = 1\n").unwrap();
    let directory_c = CString::new(directory.to_string_lossy().as_ref()).unwrap();
    let mut config = elara::elara_default_config();
    config.capabilities = ELARA_CAP_SANDBOX;
    let state = elara::elara_open_with_config(&config);
    assert!(!state.is_null());
    assert_eq!(
        elara::elara_add_module_search_dir(state, directory_c.as_ptr()),
        FfiStatus::Ok
    );
    for key in ["native_only", "script_only"] {
        let source = CString::new(format!("import \"{key}\" as m\n")).unwrap();
        let mut result = Value::NIL;
        assert_eq!(
            elara::elara_eval(state, module_name.as_ptr(), source.as_ptr(), &mut result),
            FfiStatus::ErrModule
        );
        let error = unsafe { CStr::from_ptr(elara::elara_last_error(state)) }
            .to_string_lossy()
            .into_owned();
        assert!(
            error.contains(&format!("Module not found: '{key}'")),
            "{error}"
        );
    }
    elara::elara_close(state);
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn sys_telemetry_and_fiber_gc_modules_bypass_capability_bits() {
    let mut alloc = elara::gc::GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = elara::value::InternPool::new(1);
    let fiber_table =
        table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("fiber table");
    let gc_table = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("gc table");
    let sys_table = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("sys table");
    let math_table = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("math table");
    let mut cache = ModuleCache::new(0);
    assert!(cache.register_intrinsic("fiber", fiber_table).is_ok());
    assert!(cache.register_intrinsic("gc", gc_table).is_ok());
    assert!(cache.register_intrinsic("sys", sys_table).is_ok());
    assert!(cache.register_intrinsic("math", math_table).is_ok());
    let mut loader = |_: &str, _: &mut ModuleCache| -> Result<Value, ModuleError> {
        Err(ModuleError::not_found("unexpected loader"))
    };
    for (key, table) in [("fiber", fiber_table), ("gc", gc_table), ("sys", sys_table)] {
        let exports = cache
            .load_module(key, &mut loader)
            .expect("always available");
        assert_eq!(exports, table);
        assert!(table_is_frozen(exports));
    }
    let error = cache
        .load_module("math", &mut loader)
        .expect_err("math disabled");
    assert_eq!(error.status, ElaraStatus::ErrModule);
    assert_eq!(
        error.message,
        "Module 'math' is disabled by sandbox capabilities"
    );

    let registry = PreludeRegistry::new();
    for (name, table) in [("fiber", fiber_table), ("gc", gc_table), ("sys", sys_table)] {
        assert_eq!(
            registry.resolve_binding(name, &mut cache).expect("binding"),
            Some(PreludeBinding::IntrinsicModule(table))
        );
    }

    let mut context = SysContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let sys = SysModule::new();
    let version = sys.version(&mut context).expect("version");
    let version_bytes = unsafe { (*version.as_obj().cast::<ObjString>()).as_bytes().to_vec() };
    assert_eq!(version_bytes, b"Elara 1.0.0");
    assert!(
        sys.clock_ns(&mut context, &[])
            .expect("clock")
            .to_i64()
            .expect("int clock")
            >= 0
    );
    let memory = sys.mem_used(&mut context, &[]).expect("memory");
    assert_eq!(
        memory.to_i64().expect("int memory") as usize,
        context.alloc.bytes_allocated
    );
    let gas = sys.gas_remaining(&mut context, &[]).expect("gas");
    assert_eq!(gas.to_i64(), Some(-1));
    context.gas_limit = 10;
    context.gas_remaining = 4;
    let gas = sys.gas_remaining(&mut context, &[]).expect("gas");
    assert_eq!(gas.to_i64(), Some(4));
}

static NATIVE_OPEN_CALLS: AtomicUsize = AtomicUsize::new(0);
static NATIVE_OPEN_UD: AtomicUsize = AtomicUsize::new(0);
static HOST_LOADER_CALLS: AtomicUsize = AtomicUsize::new(0);
static HOST_LOADER_UD: AtomicUsize = AtomicUsize::new(0);
static HOST_LOADER_KEY_OK: AtomicBool = AtomicBool::new(false);
static HOST_LOADER_SOURCE: &[u8] = b"export const X = 1\n";

unsafe extern "C" fn native_module_open(
    state: *mut ElaraState,
    ud: *mut c_void,
    out_exports: *mut Value,
) -> FfiStatus {
    NATIVE_OPEN_CALLS.fetch_add(1, Ordering::SeqCst);
    NATIVE_OPEN_UD.store(ud as usize, Ordering::SeqCst);
    let table = elara::elara_new_table(state);
    // SAFETY: The runtime passes a valid out pointer.
    unsafe {
        *out_exports = table;
    }
    if elara::elara_is_table(state, table) {
        FfiStatus::Ok
    } else {
        FfiStatus::ErrOom
    }
}

unsafe extern "C" fn host_module_loader(
    _state: *mut ElaraState,
    specifier: *const c_char,
    out_bytes: *mut *const u8,
    out_len: *mut usize,
    out_is_bytecode: *mut bool,
    ud: *mut c_void,
) -> FfiStatus {
    HOST_LOADER_CALLS.fetch_add(1, Ordering::SeqCst);
    HOST_LOADER_UD.store(ud as usize, Ordering::SeqCst);
    // SAFETY: The runtime passes a valid normalized specifier string.
    let specifier = unsafe { CStr::from_ptr(specifier) };
    if specifier.to_bytes() == b"host_mod" {
        HOST_LOADER_KEY_OK.store(true, Ordering::SeqCst);
        // SAFETY: The output pointers are valid for this callback.
        unsafe {
            *out_bytes = HOST_LOADER_SOURCE.as_ptr();
            *out_len = HOST_LOADER_SOURCE.len();
            *out_is_bytecode = false;
        }
    } else {
        // SAFETY: The output pointers are valid for this callback.
        unsafe {
            *out_bytes = null();
            *out_len = 0;
            *out_is_bytecode = false;
        }
    }
    FfiStatus::Ok
}

#[test]
fn sandbox_skips_filesystem_and_native_candidates_as_module_not_found() {
    let directory =
        std::env::temp_dir().join(format!("elara_ffi_sandbox_iso_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("fs_only.ela"), b"export const X = 1\n").unwrap();
    std::fs::write(directory.join("native_only.so"), b"not an ELF").unwrap();
    let directory_c = CString::new(directory.to_string_lossy().as_ref()).unwrap();
    let module_name = CString::new("sandbox_iso").unwrap();

    let mut config = elara::elara_default_config();
    config.capabilities = ELARA_CAP_SAFE_DEFAULT;
    let state = elara::elara_open_with_config(&config);
    assert!(!state.is_null());
    assert_eq!(
        elara::elara_add_module_search_dir(state, directory_c.as_ptr()),
        FfiStatus::Ok
    );
    for key in ["fs_only", "native_only"] {
        let source = CString::new(format!("import \"{key}\" as m\n")).unwrap();
        let mut result = Value::NIL;
        assert_eq!(
            elara::elara_eval(state, module_name.as_ptr(), source.as_ptr(), &mut result),
            FfiStatus::ErrModule
        );
        let error = unsafe { CStr::from_ptr(elara::elara_last_error(state)) }
            .to_string_lossy()
            .into_owned();
        assert!(
            error.contains(&format!("Module not found: '{key}'")),
            "{error}"
        );
    }
    elara::elara_close(state);

    config.capabilities = ELARA_CAP_SAFE_DEFAULT | ELARA_CAP_SYS_ENV;
    let state = elara::elara_open_with_config(&config);
    assert!(!state.is_null());
    assert_eq!(
        elara::elara_add_module_search_dir(state, directory_c.as_ptr()),
        FfiStatus::Ok
    );
    let source = CString::new("import \"fs_only\" as m\n").unwrap();
    let mut result = Value::NIL;
    assert_eq!(
        elara::elara_eval(state, module_name.as_ptr(), source.as_ptr(), &mut result),
        FfiStatus::Ok
    );
    let native_source = CString::new("import \"native_only\" as m\n").unwrap();
    assert_eq!(
        elara::elara_eval(
            state,
            module_name.as_ptr(),
            native_source.as_ptr(),
            &mut result
        ),
        FfiStatus::ErrModule
    );
    let error = unsafe { CStr::from_ptr(elara::elara_last_error(state)) }
        .to_string_lossy()
        .into_owned();
    assert!(error.contains("Module not found: 'native_only'"), "{error}");

    for (specifier, expected) in [
        ("a/../escape", "Module path traversal rejected"),
        ("../escape", "Relative import requires a file anchor"),
        ("/absolute", "Module path is absolute: '/absolute'"),
        ("bad\\path", "Module path traversal rejected"),
    ] {
        let escaped = specifier.replace('\\', "\\\\");
        let source = CString::new(format!("import \"{escaped}\" as m\n")).unwrap();
        let mut result = Value::NIL;
        assert_eq!(
            elara::elara_eval(state, module_name.as_ptr(), source.as_ptr(), &mut result),
            FfiStatus::ErrModule
        );
        let error = unsafe { CStr::from_ptr(elara::elara_last_error(state)) }
            .to_string_lossy()
            .into_owned();
        assert!(error.contains(expected), "{specifier}: {error}");
    }
    elara::elara_close(state);
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn host_registered_native_and_loader_work_without_native_capability() {
    NATIVE_OPEN_CALLS.store(0, Ordering::SeqCst);
    HOST_LOADER_CALLS.store(0, Ordering::SeqCst);
    HOST_LOADER_KEY_OK.store(false, Ordering::SeqCst);
    let mut config = elara::elara_default_config();
    config.capabilities = 0;
    let state = elara::elara_open_with_config(&config);
    assert!(!state.is_null());
    let native_name = CString::new("native_mod.ela").unwrap();
    let native_ud = 0x1111usize as *mut c_void;
    elara::elara_register_native_module(
        state,
        native_name.as_ptr(),
        Some(native_module_open),
        native_ud,
    );
    let loader_ud = 0x2222usize as *mut c_void;
    elara::elara_set_module_loader(state, Some(host_module_loader), loader_ud);
    let module_name = CString::new("host_imports").unwrap();

    let native_source = CString::new("import \"native_mod\" as m\n").unwrap();
    let mut result = Value::NIL;
    assert_eq!(
        elara::elara_eval(
            state,
            module_name.as_ptr(),
            native_source.as_ptr(),
            &mut result
        ),
        FfiStatus::Ok
    );
    assert!(NATIVE_OPEN_CALLS.load(Ordering::SeqCst) >= 1);
    assert_eq!(NATIVE_OPEN_UD.load(Ordering::SeqCst), native_ud as usize);

    let host_source = CString::new("import \"host_mod\" as m\n").unwrap();
    assert_eq!(
        elara::elara_eval(
            state,
            module_name.as_ptr(),
            host_source.as_ptr(),
            &mut result
        ),
        FfiStatus::Ok
    );
    assert!(HOST_LOADER_CALLS.load(Ordering::SeqCst) >= 1);
    assert!(HOST_LOADER_KEY_OK.load(Ordering::SeqCst));
    assert_eq!(HOST_LOADER_UD.load(Ordering::SeqCst), loader_ud as usize);
    elara::elara_close(state);
}

#[test]
fn ffi_close_frees_everything_and_handles_null_safely() {
    reset_counters();
    elara::elara_close(null_mut());

    let default_state = elara::elara_open();
    assert!(!default_state.is_null());
    elara::elara_close(default_state);

    let mut config: ElaraConfig = elara::elara_default_config();
    config.alloc_fn = Some(counting_alloc);
    let state = elara::elara_open_with_config(&config);
    assert!(!state.is_null());
    assert!(ALLOCATIONS.load(Ordering::SeqCst) > 0);
    assert!(LIVE_BLOCKS.load(Ordering::SeqCst) > 0);
    assert!(LIVE_BYTES.load(Ordering::SeqCst) > 0);
    elara::elara_close(state);
    assert_eq!(LIVE_BLOCKS.load(Ordering::SeqCst), 0);
    assert_eq!(LIVE_BYTES.load(Ordering::SeqCst), 0);
    assert!(FREES.load(Ordering::SeqCst) >= ALLOCATIONS.load(Ordering::SeqCst));

    let null_state = elara::elara_open_with_config(null_mut());
    assert!(!null_state.is_null());
    elara::elara_close(null_state);
    elara::elara_close(null_mut());
}

#[test]
fn sys_env_and_args_require_sys_env_capability_with_exact_messages() {
    stdlib_cases::sys_env::sys_env_and_args_require_sys_env_capability_with_exact_messages();
}
