use core::ffi::{CStr, c_char, c_void};
use core::ptr::{NonNull, null, null_mut};
use std::ffi::CString;
use std::mem::size_of;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use elara::compiler::{Instruction, OP_LOADI, OP_RETURN, OP_YIELD, ProtoBuilder, ProtoContext};
use elara::ffi::{ElaraCallContext, ElaraConfig, ElaraState, ElaraUserdataDesc, FfiStatus};
use elara::gc::default_alloc_fn;
use elara::status::ElaraStatus;
use elara::value::{GcHeader, ObjString, ObjType, Value};
use elara::vm::{ELARA_CAP_SAFE_DEFAULT, ELARA_CAP_STDIO, ELARA_CAP_SYS_ENV, ObjClosure, Vm};

mod common;
mod stdlib_cases;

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
