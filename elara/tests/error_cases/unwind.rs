use core::ptr::null_mut;
use std::cell::RefCell;
use std::rc::Rc;

use elara::compiler::{DeferFailure, DeferRuntime, PcallContext, protected_call};
use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{GcHeader, InternPool, ObjString, ObjTuple, ObjType, Value};
use elara::vm::{RaisedError, is_catchable_status, skips_defer_hooks};

fn tuple_values(value: Value) -> Vec<Value> {
    assert!(value.is_obj_type(ObjType::Tuple), "expected tuple");
    // SAFETY: The value tag was verified as ObjType::Tuple and points to a
    // live immutable ObjTuple.
    unsafe { (*value.as_obj().cast::<ObjTuple>()).values().to_vec() }
}

fn intern_value(
    pool: &mut InternPool,
    alloc: &mut GcAllocator,
    all_objects: &mut *mut GcHeader,
    bytes: &[u8],
) -> Value {
    let string = pool
        .new_string(alloc, all_objects, 0, bytes)
        .expect("interned string");
    Value::from_obj(string.cast::<GcHeader>(), ObjType::String)
}

fn function_value(header: &mut GcHeader) -> Value {
    Value::from_obj(
        core::ptr::NonNull::new(&raw mut *header).expect("non-null"),
        ObjType::Closure,
    )
}

fn cleanup_objects(alloc: &mut GcAllocator, all_objects: *mut GcHeader, pool: &mut InternPool) {
    // SAFETY: Every object on `all_objects` was allocated by the constructors
    // and interning pool above; buffers are freed before their headers.
    unsafe {
        let mut current = all_objects;
        while !current.is_null() {
            let next = (*current).next;
            match (*current).obj_type {
                ObjType::String => {
                    let string = current.cast::<ObjString>();
                    let bytes = ObjString::alloc_size((*string).byte_len as usize);
                    alloc.free_bytes(current.cast::<u8>(), bytes);
                }
                ObjType::Tuple => {
                    let tuple = current.cast::<ObjTuple>();
                    alloc.free_bytes(
                        current.cast::<u8>(),
                        ObjTuple::alloc_size((*tuple).len as usize),
                    );
                }
                _ => {}
            }
            current = next;
        }
    }
    pool.clear_buckets(alloc);
    assert_eq!(alloc.bytes_allocated, 0);
}

pub fn pcall_catches_runtime_panic_and_module_and_verify_errors() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let panic_string = intern_value(&mut pool, &mut alloc, &mut all_objects, b"panic payload");
    let module_string = intern_value(&mut pool, &mut alloc, &mut all_objects, b"module failed");
    let syntax_string = intern_value(&mut pool, &mut alloc, &mut all_objects, b"syntax failed");
    let verify_string = intern_value(&mut pool, &mut alloc, &mut all_objects, b"verify failed");
    let type_string = intern_value(&mut pool, &mut alloc, &mut all_objects, b"type failed");
    let mut context = PcallContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let mut callee_header = GcHeader::new(ObjType::Closure, 0);
    let callee = function_value(&mut callee_header);
    let outcome = Rc::new(RefCell::new(Ok(Value::NIL)));
    let mut invoke = {
        let outcome = Rc::clone(&outcome);
        move |_: Value, _: &[Value]| -> Result<Value, RaisedError> { outcome.borrow().clone() }
    };

    let cases = [
        (ElaraStatus::ErrRuntime, Value::from_i48(7)),
        (ElaraStatus::ErrRuntime, panic_string),
        (ElaraStatus::ErrModule, module_string),
        (ElaraStatus::ErrSyntax, syntax_string),
        (ElaraStatus::ErrVerify, verify_string),
        (ElaraStatus::ErrType, type_string),
    ];
    for (status, payload) in cases {
        assert!(is_catchable_status(status));
        *outcome.borrow_mut() = Err(RaisedError::at(status, "failure", payload));
        let result = protected_call(Some(callee), &[], &mut context, &mut invoke)
            .expect("catchable error is caught");
        assert_eq!(tuple_values(result), [Value::FALSE, payload]);
    }
    assert!(!is_catchable_status(ElaraStatus::ErrGas));
    assert!(!is_catchable_status(ElaraStatus::ErrOom));
    assert!(!is_catchable_status(ElaraStatus::Ok));
    assert!(!is_catchable_status(ElaraStatus::Yield));

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}

pub fn gas_and_oom_bypass_pcall_skip_defer_hooks_and_unwind_to_host() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let mut context = PcallContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let mut callee_header = GcHeader::new(ObjType::Closure, 0);
    let callee = function_value(&mut callee_header);
    let outcome = Rc::new(RefCell::new(Ok(Value::NIL)));
    let mut invoke = {
        let outcome = Rc::clone(&outcome);
        move |_: Value, _: &[Value]| -> Result<Value, RaisedError> { outcome.borrow().clone() }
    };

    for status in [ElaraStatus::ErrGas, ElaraStatus::ErrOom] {
        assert!(skips_defer_hooks(status));
        assert!(!is_catchable_status(status));
        *outcome.borrow_mut() = Err(RaisedError::at(status, "limit", Value::from_i48(9)));
        let error = protected_call(Some(callee), &[], &mut context, &mut invoke)
            .expect_err("limit bypasses pcall");
        assert_eq!(error.status, status);
        assert_eq!(error.message, "limit");
        assert_eq!(error.payload, Value::from_i48(9));
    }

    let mut block_header = GcHeader::new(ObjType::Closure, 0);
    let block = function_value(&mut block_header);
    let calls = Rc::new(RefCell::new(Vec::new()));
    let mut defer_invoke = {
        let calls = Rc::clone(&calls);
        move |callee: Value, args: &[Value]| -> Result<Value, DeferFailure> {
            calls.borrow_mut().push((callee, args.to_vec()));
            Ok(Value::NIL)
        }
    };

    for status in [ElaraStatus::ErrGas, ElaraStatus::ErrOom] {
        calls.borrow_mut().clear();
        let mut runtime = DeferRuntime::new();
        runtime.enter_frame();
        runtime.push_block(block);
        runtime.enter_scope();
        runtime.push_block(block);
        runtime.enter_frame();
        runtime.push_block(block);
        let failure = DeferFailure::new(status, "limit", Value::from_i48(9));
        let returned = runtime
            .unwind_to_host(failure.clone(), &mut defer_invoke)
            .expect_err("limit unwinds to host");
        assert_eq!(returned, failure);
        assert_eq!(runtime.frame_depth(), 0);
        assert_eq!(runtime.scope_depth(), 0);
        assert!(
            calls.borrow().is_empty(),
            "limit errors must skip defer hooks"
        );
    }

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
