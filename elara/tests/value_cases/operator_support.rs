use elara::ast::{BinaryOp, UnaryOp};
use elara::status::ElaraStatus;
use elara::value::{
    GcHeader, ObjString, ObjType, OperatorContext, OperatorError, OperatorInvoker, Value,
    binary_operator, unary_operator,
};

pub fn string_value(context: &mut OperatorContext<'_>, bytes: &[u8]) -> Value {
    let alloc = &mut *context.alloc;
    let all_objects = &mut *context.all_objects;
    let pool = &mut *context.pool;
    let string = pool
        .new_string(alloc, all_objects, context.gc_color, bytes)
        .expect("string allocation");
    Value::from_obj(string.cast::<GcHeader>(), ObjType::String)
}

pub fn string_bytes(value: Value) -> Vec<u8> {
    assert!(value.is_obj_type(ObjType::String), "expected string");
    // SAFETY: The value tag was verified as ObjType::String and points to a
    // live immutable ObjString.
    unsafe { (*value.as_obj().cast::<ObjString>()).as_bytes().to_vec() }
}

pub fn run_binary(
    op: BinaryOp,
    left: Value,
    right: Value,
    context: &mut OperatorContext<'_>,
    invoke: &mut OperatorInvoker<'_>,
) -> Result<Value, OperatorError> {
    binary_operator(op, left, right, context, invoke)
}

pub fn run_unary(
    op: UnaryOp,
    value: Value,
    context: &mut OperatorContext<'_>,
    invoke: &mut OperatorInvoker<'_>,
) -> Result<Value, OperatorError> {
    unary_operator(op, value, context, invoke)
}

pub fn assert_operator_error<T: core::fmt::Debug>(result: Result<T, OperatorError>, message: &str) {
    let error = result.expect_err("expected operator error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}
