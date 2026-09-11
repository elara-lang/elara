use core::ptr::NonNull;

use elara::ast::{BinaryOp, UnaryOp};
use elara::value::{
    ELARA_INT48_MAX, ObjBoxedI64, ObjType, OperatorContext, OperatorInvoker, Value,
};

use super::operator_support::{assert_operator_error, run_binary, run_unary};

pub fn check_operators_arithmetic(
    context: &mut OperatorContext<'_>,
    invoke: &mut OperatorInvoker<'_>,
) {
    let boxed_sum = run_binary(
        BinaryOp::Add,
        Value::from_i48(ELARA_INT48_MAX),
        Value::from_i48(1),
        context,
        invoke,
    )
    .expect("boxed addition");
    assert_eq!(boxed_sum.to_i64(), Some(ELARA_INT48_MAX + 1));
    assert!(boxed_sum.is_obj_type(ObjType::BoxedI64));

    let mut max_box = ObjBoxedI64::new(i64::MAX, 0);
    let max_value = Value::from_obj(
        NonNull::new(&raw mut max_box.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    let wrapped = run_binary(
        BinaryOp::Add,
        max_value,
        Value::from_i48(1),
        context,
        invoke,
    )
    .expect("wrapping addition");
    assert_eq!(wrapped.to_i64(), Some(i64::MIN));
    let mut min_box = ObjBoxedI64::new(i64::MIN, 0);
    let min_value = Value::from_obj(
        NonNull::new(&raw mut min_box.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    let sub_wrapped = run_binary(
        BinaryOp::Sub,
        min_value,
        Value::from_i48(1),
        context,
        invoke,
    )
    .expect("wrapping subtraction");
    assert_eq!(sub_wrapped.to_i64(), Some(i64::MAX));
    let mul_wrapped = run_binary(
        BinaryOp::Mul,
        max_value,
        Value::from_i48(2),
        context,
        invoke,
    )
    .expect("wrapping multiplication");
    assert_eq!(mul_wrapped.to_i64(), Some(-2));

    let mixed = run_binary(
        BinaryOp::Add,
        Value::from_i48(1),
        Value::from_f64(2.5),
        context,
        invoke,
    )
    .expect("mixed addition");
    assert!(mixed.is_float());
    assert_eq!(mixed.as_f64(), 3.5);
    let division = run_binary(
        BinaryOp::Div,
        Value::from_i48(5),
        Value::from_i48(2),
        context,
        invoke,
    )
    .expect("integer division promotes");
    assert!(division.is_float());
    assert_eq!(division.as_f64(), 2.5);
    let div_zero = run_binary(
        BinaryOp::Div,
        Value::from_i48(5),
        Value::from_i48(0),
        context,
        invoke,
    )
    .expect("division by zero is IEEE");
    assert!(div_zero.is_float());
    assert!(div_zero.as_f64().is_infinite());
    let nan_div = run_binary(
        BinaryOp::Div,
        Value::from_f64(0.0),
        Value::from_f64(0.0),
        context,
        invoke,
    )
    .expect("zero divided by zero");
    assert!(nan_div.as_f64().is_nan());
    assert_eq!(
        run_binary(
            BinaryOp::Mod,
            Value::from_i48(-5),
            Value::from_i48(2),
            context,
            invoke
        )
        .expect("int modulo")
        .to_i64(),
        Some(-1)
    );
    assert_eq!(
        run_binary(
            BinaryOp::Mod,
            Value::from_f64(-5.0),
            Value::from_f64(2.0),
            context,
            invoke
        )
        .expect("float modulo")
        .as_f64(),
        -1.0
    );
    assert_operator_error(
        run_binary(
            BinaryOp::Mod,
            Value::from_i48(5),
            Value::from_i48(0),
            context,
            invoke,
        ),
        "Modulo by zero",
    );
    assert_operator_error(
        run_binary(
            BinaryOp::Mod,
            Value::from_f64(5.0),
            Value::from_f64(0.0),
            context,
            invoke,
        ),
        "Modulo by zero",
    );
    let power = run_binary(
        BinaryOp::Pow,
        Value::from_i48(2),
        Value::from_i48(3),
        context,
        invoke,
    )
    .expect("power");
    assert!(power.is_float());
    assert_eq!(power.as_f64(), 8.0);

    assert_eq!(
        run_binary(
            BinaryOp::BitAnd,
            Value::from_i48(6),
            Value::from_i48(3),
            context,
            invoke
        )
        .expect("bit and"),
        Value::from_i48(2)
    );
    assert_eq!(
        run_binary(
            BinaryOp::BitOr,
            Value::from_i48(6),
            Value::from_i48(3),
            context,
            invoke
        )
        .expect("bit or"),
        Value::from_i48(7)
    );
    assert_eq!(
        run_binary(
            BinaryOp::BitXor,
            Value::from_i48(6),
            Value::from_i48(3),
            context,
            invoke
        )
        .expect("bit xor"),
        Value::from_i48(5)
    );
    assert_eq!(
        run_binary(
            BinaryOp::Shl,
            Value::from_i48(1),
            Value::from_i48(65),
            context,
            invoke
        )
        .expect("shift left"),
        Value::from_i48(2)
    );
    assert_eq!(
        run_binary(
            BinaryOp::Shr,
            Value::from_i48(16),
            Value::from_i48(2),
            context,
            invoke
        )
        .expect("shift right"),
        Value::from_i48(4)
    );
    assert_operator_error(
        run_binary(
            BinaryOp::BitAnd,
            Value::from_i48(6),
            Value::from_f64(3.0),
            context,
            invoke,
        ),
        "Attempt to perform '&' on int and float",
    );
    assert_eq!(
        run_unary(UnaryOp::BitNot, Value::from_i48(0), context, invoke).expect("bit not"),
        Value::from_i48(-1)
    );
    assert_eq!(
        run_unary(UnaryOp::Neg, Value::from_i48(5), context, invoke).expect("negate"),
        Value::from_i48(-5)
    );
    assert_eq!(
        run_unary(UnaryOp::Not, Value::from_i48(0), context, invoke).expect("not int"),
        Value::FALSE
    );
    assert_eq!(
        run_unary(UnaryOp::Not, Value::NIL, context, invoke).expect("not nil"),
        Value::TRUE
    );

    assert_operator_error(
        run_unary(UnaryOp::BitNot, Value::from_f64(1.0), context, invoke),
        "Attempt to perform '~' on float",
    );
}
