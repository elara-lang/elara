use core::ptr::null_mut;

use elara::gc::GcAllocator;
use elara::value::{GcHeader, InternPool, OperatorContext, OperatorError, Value};

use super::operators_arithmetic::check_operators_arithmetic;
use super::operators_values::check_operators_values;
use super::table_support::cleanup_objects;

pub fn check_native_operators() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    {
        let mut context = OperatorContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let mut invoke = |_: Value, _: &[Value]| -> Result<Value, OperatorError> {
            panic!("unexpected metamethod invocation")
        };
        check_operators_arithmetic(&mut context, &mut invoke);
        check_operators_values(&mut context, &mut invoke);
    }
    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
