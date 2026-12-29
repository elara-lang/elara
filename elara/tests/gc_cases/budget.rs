use core::ptr::null_mut;

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::stdlib::{GcContext, GcError, GcModule};
use elara::value::{GcHeader, InternPool, Value};

use super::support::cleanup_objects;

fn assert_error<T: core::fmt::Debug>(result: Result<T, GcError>, message: &str) {
    let error = result.expect_err("expected gc error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

pub fn gc_set_pause_budget_validates_positive_values() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let mut context = GcContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let module = GcModule::new();
    let i = Value::from_i48;

    assert_eq!(
        module
            .pause_budget(&context, &[])
            .expect("default pause budget"),
        i(500)
    );
    assert_eq!(
        module
            .set_pause_budget(&mut context, &[i(100)])
            .expect("set budget"),
        Value::NIL
    );
    assert_eq!(
        module
            .pause_budget(&context, &[])
            .expect("updated pause budget"),
        i(100)
    );
    assert_eq!(
        module
            .set_pause_budget(&mut context, &[i(1)])
            .expect("minimal budget"),
        Value::NIL
    );
    assert_eq!(
        module
            .pause_budget(&context, &[])
            .expect("minimal pause budget"),
        i(1)
    );
    assert_eq!(
        module.bytes_used(&mut context, &[]).expect("empty heap"),
        i(0)
    );

    assert_error(
        module.set_pause_budget(&mut context, &[i(0)]),
        "gc.set_pause_budget expects a positive integer",
    );
    assert_error(
        module.set_pause_budget(&mut context, &[i(-5)]),
        "gc.set_pause_budget expects a positive integer",
    );
    assert_error(
        module.set_pause_budget(&mut context, &[Value::from_f64(1.0)]),
        "gc.set_pause_budget expects an int",
    );
    assert_error(
        module.set_pause_budget(&mut context, &[Value::NIL]),
        "gc.set_pause_budget expects an int",
    );
    assert_error(
        module.set_pause_budget(&mut context, &[]),
        "gc.set_pause_budget expects 1 argument",
    );
    assert_error(
        module.set_pause_budget(&mut context, &[i(1), i(2)]),
        "gc.set_pause_budget expects 1 argument",
    );
    assert_error(
        module.pause_budget(&context, &[i(1)]),
        "gc.pause_budget expects 0 arguments",
    );
    assert_error(
        module.bytes_used(&mut context, &[i(1)]),
        "gc.bytes_used expects 0 arguments",
    );
    assert_error(
        module.collect(&mut context, &[i(1)]),
        "gc.collect expects 0 arguments",
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
