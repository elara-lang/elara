use core::ffi::{CStr, c_void};
use core::ptr::null;
use std::ffi::CString;
use std::sync::atomic::{AtomicBool, Ordering};

use elara::compiler::{
    Instruction, OP_CALL, OP_LOADI, OP_RETURN, OP_YIELD, ProtoBuilder, ProtoContext,
};
use elara::ffi::{ElaraCallContext, ElaraState, FfiStatus};
use elara::value::{GcHeader, ObjType, Value};
use elara::vm::ObjClosure;

fn build_closure(state: *mut ElaraState, builder: ProtoBuilder) -> Value {
    // SAFETY: `state` is a live state pointer from `elara_open`.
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
        core::ptr::NonNull::new(closure.cast::<GcHeader>()).expect("non-null"),
        ObjType::Closure,
    )
}

fn last_error(state: *mut ElaraState) -> String {
    // SAFETY: `state` is a live state pointer.
    unsafe { CStr::from_ptr(elara::elara_last_error(state)) }
        .to_string_lossy()
        .into_owned()
}

struct ReentrantState {
    identity: Value,
    yielding: Value,
    call_ok: AtomicBool,
    eval_ok: AtomicBool,
    resume_rejected: AtomicBool,
    yield_rejected: AtomicBool,
}

unsafe extern "C" fn native_callback(
    state: *mut ElaraState,
    context: *mut ElaraCallContext,
) -> FfiStatus {
    let userdata = elara::elara_context_userdata(context);
    // SAFETY: `userdata` points to the live test state for this call.
    let state_data = unsafe { &*(userdata as *const ReentrantState) };

    let argument = elara::elara_val_int(state, 42);
    let mut call_result = Value::NIL;
    let call_status = elara::elara_call(state, state_data.identity, &argument, 1, &mut call_result);
    if call_status == FfiStatus::Ok && call_result.to_i64() == Some(42) {
        state_data.call_ok.store(true, Ordering::SeqCst);
    }

    let name = CString::new("nested_eval").unwrap();
    let source = CString::new("export const N = 77\n").unwrap();
    let mut exports = Value::NIL;
    if elara::elara_eval(state, name.as_ptr(), source.as_ptr(), &mut exports) == FfiStatus::Ok {
        let key = elara::elara_val_string(state, b"N".as_ptr().cast(), 1);
        let mut value = Value::NIL;
        if elara::elara_table_get(state, exports, key, &mut value) == FfiStatus::Ok
            && value.to_i64() == Some(77)
        {
            state_data.eval_ok.store(true, Ordering::SeqCst);
        }
    }

    elara::elara_gc_collect(state);

    let root_fiber = elara::elara_current_fiber(state);
    let mut resumed = Value::NIL;
    let resume_status = elara::elara_resume(state, root_fiber, null(), 0, &mut resumed);
    if resume_status == FfiStatus::ErrRuntime
        && last_error(state).contains("Cannot resume non-suspended fiber")
    {
        state_data.resume_rejected.store(true, Ordering::SeqCst);
    }

    let mut yielded = Value::NIL;
    let yield_status = elara::elara_call(state, state_data.yielding, null(), 0, &mut yielded);
    if yield_status == FfiStatus::ErrRuntime
        && last_error(state) == "Cannot yield across C-FFI call boundary"
    {
        state_data.yield_rejected.store(true, Ordering::SeqCst);
    }

    let mut call_after = Value::NIL;
    if elara::elara_call(state, state_data.identity, &argument, 1, &mut call_after) == FfiStatus::Ok
        && call_after.to_i64() == Some(42)
    {
        state_data.call_ok.store(true, Ordering::SeqCst);
    }

    elara::elara_return(context, Value::from_i48(99));
    FfiStatus::Ok
}

pub fn native_callbacks_are_reentrant_and_yield_across_boundary_is_rejected() {
    let state = elara::elara_open();
    assert!(!state.is_null());

    let mut identity_builder = ProtoBuilder::new("identity");
    identity_builder.num_params = 1;
    identity_builder.max_stack_size = 2;
    identity_builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 1);
    let identity = build_closure(state, identity_builder);

    let mut yield_builder = ProtoBuilder::new("yielding");
    yield_builder.max_stack_size = 4;
    yield_builder.emit(Instruction::make_asbx(OP_LOADI, 0, 123), 1);
    yield_builder.emit(Instruction::make_abc(OP_YIELD, 0, 1, 0), 1);
    yield_builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 1);
    let yielding = build_closure(state, yield_builder);

    let mut invoke_builder = ProtoBuilder::new("invoke");
    invoke_builder.num_params = 1;
    invoke_builder.max_stack_size = 4;
    invoke_builder.emit(Instruction::make_abc(OP_CALL, 0, 1, 1), 1);
    invoke_builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 1);
    let invoke = build_closure(state, invoke_builder);

    elara::elara_gc_push_root(state, identity);
    elara::elara_gc_push_root(state, yielding);
    elara::elara_gc_push_root(state, invoke);

    let data = ReentrantState {
        identity,
        yielding,
        call_ok: AtomicBool::new(false),
        eval_ok: AtomicBool::new(false),
        resume_rejected: AtomicBool::new(false),
        yield_rejected: AtomicBool::new(false),
    };
    let native = elara::elara_val_native_fn(
        state,
        Some(native_callback),
        (&raw const data).cast_mut().cast::<c_void>(),
    );
    assert!(!elara::elara_is_nil(native));
    elara::elara_gc_push_root(state, native);
    let args = [native];
    let mut result = Value::NIL;
    assert_eq!(
        elara::elara_call(state, invoke, args.as_ptr(), 1, &mut result),
        FfiStatus::Ok,
        "{}",
        last_error(state)
    );
    assert_eq!(result.to_i64(), Some(99));
    assert!(data.call_ok.load(Ordering::SeqCst));
    assert!(data.eval_ok.load(Ordering::SeqCst));
    assert!(data.resume_rejected.load(Ordering::SeqCst));
    assert!(data.yield_rejected.load(Ordering::SeqCst));
    elara::elara_close(state);

    let build_script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("repo root")
        .join(".make/build-linux.sh");
    let script = std::fs::read_to_string(build_script).expect("build-linux script");
    assert!(script.contains("rustc --release --bin elara"));
    assert!(script.contains("-C link-arg=-Wl,--export-dynamic"));
}
