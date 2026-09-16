use core::ptr::null_mut;
use std::cell::RefCell;
use std::rc::Rc;

use elara::compiler::{DeferFailure, DeferRuntime};
use elara::gc::GcAllocator;
use elara::value::{GcHeader, InternPool, Value};

use super::support::{cleanup_objects, close_table, function_value, intern_value};

pub fn defer_runs_on_return_break_continue_and_error_unwinding_with_err_argument() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let key_close = intern_value(&mut pool, &mut alloc, &mut all_objects, b"__close");
    let mut block_one_header = GcHeader::new(elara::value::ObjType::Closure, 0);
    let block_one = function_value(&mut block_one_header);
    let mut block_two_header = GcHeader::new(elara::value::ObjType::Closure, 0);
    let block_two = function_value(&mut block_two_header);
    let mut close_one_header = GcHeader::new(elara::value::ObjType::Closure, 0);
    let close_one = function_value(&mut close_one_header);
    let mut close_two_header = GcHeader::new(elara::value::ObjType::Closure, 0);
    let close_two = function_value(&mut close_two_header);

    let calls = Rc::new(RefCell::new(Vec::new()));
    let mut invoke = {
        let calls = Rc::clone(&calls);
        move |callee: Value, args: &[Value]| -> Result<Value, DeferFailure> {
            calls.borrow_mut().push((callee, args.to_vec()));
            Ok(Value::NIL)
        }
    };
    let table_one = close_table(key_close, close_one, &mut alloc, &mut all_objects);
    let table_two = close_table(key_close, close_two, &mut alloc, &mut all_objects);

    let mut runtime = DeferRuntime::new();
    assert_eq!(runtime.frame_depth(), 0);
    assert_eq!(runtime.scope_depth(), 0);

    runtime.enter_frame();
    runtime.push_block(block_one);
    runtime.enter_scope();
    runtime.push_close(table_one);
    runtime.exit_block(&mut invoke).expect("block exit");
    assert_eq!(runtime.scope_depth(), 1);
    assert_eq!(
        calls.borrow().as_slice(),
        [(close_one, vec![table_one, Value::NIL])]
    );
    calls.borrow_mut().clear();
    runtime.return_from_frame(&mut invoke).expect("return");
    assert_eq!(runtime.frame_depth(), 0);
    assert_eq!(runtime.scope_depth(), 0);
    assert_eq!(calls.borrow().as_slice(), [(block_one, Vec::new())]);

    calls.borrow_mut().clear();
    runtime.enter_frame();
    runtime.push_block(block_one);
    runtime.enter_scope();
    runtime.enter_scope();
    runtime.push_close(table_one);
    runtime.break_to(2, &mut invoke).expect("break");
    assert_eq!(runtime.scope_depth(), 2);
    assert_eq!(
        calls.borrow().as_slice(),
        [(close_one, vec![table_one, Value::NIL])]
    );
    calls.borrow_mut().clear();
    runtime.enter_scope();
    runtime.push_close(table_two);
    runtime.continue_to(2, &mut invoke).expect("continue");
    assert_eq!(runtime.scope_depth(), 2);
    assert_eq!(
        calls.borrow().as_slice(),
        [(close_two, vec![table_two, Value::NIL])]
    );
    calls.borrow_mut().clear();
    runtime
        .return_from_frame(&mut invoke)
        .expect("return after loop exits");
    assert_eq!(runtime.frame_depth(), 0);
    assert_eq!(runtime.scope_depth(), 0);
    assert_eq!(calls.borrow().as_slice(), [(block_one, Vec::new())]);

    calls.borrow_mut().clear();
    runtime.enter_frame();
    runtime.push_block(block_one);
    runtime.enter_scope();
    runtime.push_close(table_one);
    runtime.push_close(table_two);
    let failure = DeferFailure::runtime("boom", Value::from_i48(77));
    let returned = runtime
        .unwind_frame(failure.clone(), &mut invoke)
        .expect_err("error unwind");
    assert_eq!(returned, failure);
    assert_eq!(runtime.frame_depth(), 0);
    assert_eq!(runtime.scope_depth(), 0);
    assert_eq!(
        calls.borrow().as_slice(),
        [
            (close_two, vec![table_two, Value::from_i48(77)]),
            (close_one, vec![table_one, Value::from_i48(77)]),
            (block_one, Vec::new()),
        ]
    );

    calls.borrow_mut().clear();
    runtime.enter_frame();
    runtime.push_close(table_one);
    runtime.enter_scope();
    runtime.push_close(table_two);
    let failure = DeferFailure::runtime("inner", Value::from_i48(5));
    let returned = runtime
        .unwind_scope(failure.clone(), &mut invoke)
        .expect_err("scope unwind");
    assert_eq!(returned, failure);
    assert_eq!(runtime.frame_depth(), 1);
    assert_eq!(runtime.scope_depth(), 1);
    runtime
        .unwind_frame(failure.clone(), &mut invoke)
        .expect_err("frame unwind");
    assert_eq!(runtime.frame_depth(), 0);
    assert_eq!(runtime.scope_depth(), 0);
    assert_eq!(
        calls.borrow().as_slice(),
        [
            (close_two, vec![table_two, Value::from_i48(5)]),
            (close_one, vec![table_one, Value::from_i48(5)]),
        ]
    );

    calls.borrow_mut().clear();
    runtime.enter_frame();
    runtime.push_close(table_one);
    runtime.enter_frame();
    runtime.push_block(block_two);
    runtime.exit_fiber(&mut invoke).expect("fiber death");
    assert_eq!(runtime.frame_depth(), 0);
    assert_eq!(runtime.scope_depth(), 0);
    assert_eq!(
        calls.borrow().as_slice(),
        [
            (block_two, Vec::new()),
            (close_one, vec![table_one, Value::NIL])
        ]
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
