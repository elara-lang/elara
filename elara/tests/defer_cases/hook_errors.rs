use core::ptr::null_mut;
use std::cell::RefCell;
use std::rc::Rc;

use elara::compiler::{DeferFailure, DeferRuntime};
use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{GcHeader, InternPool, ObjType, Value};

use super::support::{cleanup_objects, close_table, function_value, intern_value};

pub fn errors_in_close_hooks_replace_the_inflight_error_while_remaining_hooks_run() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let key_close = intern_value(&mut pool, &mut alloc, &mut all_objects, b"__close");
    let mut ok_header = GcHeader::new(ObjType::Closure, 0);
    let close_ok = function_value(&mut ok_header);
    let mut ten_header = GcHeader::new(ObjType::Closure, 0);
    let close_ten = function_value(&mut ten_header);
    let mut twenty_header = GcHeader::new(ObjType::Closure, 0);
    let close_twenty = function_value(&mut twenty_header);
    let mut oom_header = GcHeader::new(ObjType::Closure, 0);
    let close_oom = function_value(&mut oom_header);

    let calls = Rc::new(RefCell::new(Vec::new()));
    let mut invoke = {
        let calls = Rc::clone(&calls);
        move |callee: Value, args: &[Value]| -> Result<Value, DeferFailure> {
            calls.borrow_mut().push((callee, args.to_vec()));
            if callee == close_ten {
                Err(DeferFailure::runtime("first failure", Value::from_i48(10)))
            } else if callee == close_twenty {
                Err(DeferFailure::runtime("last failure", Value::from_i48(20)))
            } else if callee == close_oom {
                Err(DeferFailure::new(
                    ElaraStatus::ErrOom,
                    "out of memory",
                    Value::from_i48(99),
                ))
            } else {
                Ok(Value::NIL)
            }
        }
    };
    let table_ok = close_table(key_close, close_ok, &mut alloc, &mut all_objects);
    let table_ten = close_table(key_close, close_ten, &mut alloc, &mut all_objects);
    let table_twenty = close_table(key_close, close_twenty, &mut alloc, &mut all_objects);
    let table_oom = close_table(key_close, close_oom, &mut alloc, &mut all_objects);

    let mut runtime = DeferRuntime::new();
    runtime.enter_frame();
    runtime.enter_scope();
    runtime.push_close(table_twenty);
    runtime.push_close(table_ok);
    runtime.push_close(table_ten);
    let error = runtime
        .exit_block(&mut invoke)
        .expect_err("all hooks run and last error wins");
    assert_eq!(
        error,
        DeferFailure::runtime("last failure", Value::from_i48(20))
    );
    assert_eq!(
        calls.borrow().as_slice(),
        [
            (close_ten, vec![table_ten, Value::NIL]),
            (close_ok, vec![table_ok, Value::from_i48(10)]),
            (close_twenty, vec![table_twenty, Value::from_i48(10)]),
        ]
    );

    calls.borrow_mut().clear();
    runtime.push_close(table_ok);
    runtime.enter_scope();
    runtime.push_close(table_ok);
    runtime.push_close(table_ten);
    let initial = DeferFailure::runtime("initial", Value::from_i48(50));
    let error = runtime
        .unwind_frame(initial, &mut invoke)
        .expect_err("hook error replaces initial error");
    assert_eq!(
        error,
        DeferFailure::runtime("first failure", Value::from_i48(10))
    );
    assert_eq!(runtime.frame_depth(), 0);
    assert_eq!(runtime.scope_depth(), 0);
    assert_eq!(
        calls.borrow().as_slice(),
        [
            (close_ten, vec![table_ten, Value::from_i48(50)]),
            (close_ok, vec![table_ok, Value::from_i48(10)]),
            (close_ok, vec![table_ok, Value::from_i48(10)]),
        ]
    );

    calls.borrow_mut().clear();
    runtime.enter_frame();
    runtime.push_close(table_ok);
    let initial = DeferFailure::runtime("keep", Value::from_i48(3));
    let error = runtime
        .unwind_frame(initial.clone(), &mut invoke)
        .expect_err("initial error propagates");
    assert_eq!(error, initial);
    assert_eq!(
        calls.borrow().as_slice(),
        [(close_ok, vec![table_ok, Value::from_i48(3)])]
    );

    calls.borrow_mut().clear();
    runtime.enter_frame();
    runtime.push_close(table_ok);
    runtime.enter_scope();
    runtime.push_close(table_ok);
    runtime.push_close(table_oom);
    let initial = DeferFailure::runtime("initial", Value::from_i48(50));
    let error = runtime
        .unwind_frame(initial, &mut invoke)
        .expect_err("limit error stops remaining hooks");
    assert_eq!(error.status, ElaraStatus::ErrOom);
    assert_eq!(error.message, "out of memory");
    assert_eq!(runtime.frame_depth(), 0);
    assert_eq!(runtime.scope_depth(), 0);
    assert_eq!(
        calls.borrow().as_slice(),
        [(close_oom, vec![table_oom, Value::from_i48(50)])]
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
