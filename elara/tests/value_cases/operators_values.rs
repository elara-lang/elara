use core::ptr::NonNull;

use elara::ast::{BinaryOp, UnaryOp};
use elara::value::{
    GcHeader, ObjArray, ObjType, OperatorContext, OperatorInvoker, Value, table_from_entries,
    ternary_operator,
};

use super::operator_support::{
    assert_operator_error, run_binary, run_unary, string_bytes, string_value,
};

pub fn check_operators_values(context: &mut OperatorContext<'_>, invoke: &mut OperatorInvoker<'_>) {
    let a = string_value(context, b"a");
    let b = string_value(context, b"b");
    let ab = string_value(context, b"ab");
    let concat = run_binary(BinaryOp::Add, a, b, context, invoke).expect("string concatenation");
    assert_eq!(string_bytes(concat), b"ab");
    assert!(concat.val_equal(ab));
    assert_operator_error(
        run_binary(BinaryOp::Add, a, Value::from_i48(1), context, invoke),
        "Attempt to perform '+' on string and int",
    );
    assert_operator_error(
        run_binary(BinaryOp::Sub, a, b, context, invoke),
        "Attempt to perform '-' on string and string",
    );
    assert_eq!(
        run_binary(BinaryOp::Lt, a, b, context, invoke).expect("string less"),
        Value::TRUE
    );
    assert_eq!(
        run_binary(BinaryOp::Le, b, b, context, invoke).expect("string le"),
        Value::TRUE
    );
    assert_eq!(
        run_binary(BinaryOp::Gt, a, b, context, invoke).expect("string gt"),
        Value::FALSE
    );
    assert_operator_error(
        run_binary(BinaryOp::Lt, a, Value::from_i48(1), context, invoke),
        "Attempt to compare string and int",
    );

    assert_operator_error(
        run_unary(UnaryOp::Neg, a, context, invoke),
        "Attempt to perform '-' on string",
    );

    assert_eq!(
        run_binary(
            BinaryOp::Eq,
            Value::from_i48(1),
            Value::from_f64(1.0),
            context,
            invoke
        )
        .expect("numeric equality"),
        Value::TRUE
    );
    assert_eq!(
        run_binary(
            BinaryOp::Eq,
            Value::from_f64(f64::NAN),
            Value::from_f64(f64::NAN),
            context,
            invoke
        )
        .expect("nan equality"),
        Value::FALSE
    );
    assert_eq!(
        run_binary(
            BinaryOp::Ne,
            Value::from_f64(f64::NAN),
            Value::from_f64(f64::NAN),
            context,
            invoke
        )
        .expect("nan inequality"),
        Value::TRUE
    );
    for op in [BinaryOp::Lt, BinaryOp::Le, BinaryOp::Gt, BinaryOp::Ge] {
        assert_eq!(
            run_binary(
                op,
                Value::from_f64(f64::NAN),
                Value::from_i48(1),
                context,
                invoke
            )
            .expect("nan comparison"),
            Value::FALSE
        );
    }
    assert_eq!(
        run_binary(BinaryOp::Lt, Value::FALSE, Value::TRUE, context, invoke).expect("bool order"),
        Value::TRUE
    );
    assert_operator_error(
        run_binary(
            BinaryOp::Lt,
            Value::TRUE,
            Value::from_i48(1),
            context,
            invoke,
        ),
        "Attempt to compare bool and int",
    );
    assert_eq!(
        run_binary(
            BinaryOp::And,
            Value::NIL,
            Value::from_i48(5),
            context,
            invoke
        )
        .expect("and falsy"),
        Value::NIL
    );
    assert_eq!(
        run_binary(
            BinaryOp::And,
            Value::from_i48(1),
            Value::from_i48(5),
            context,
            invoke
        )
        .expect("and truthy"),
        Value::from_i48(5)
    );
    assert_eq!(
        run_binary(
            BinaryOp::Or,
            Value::FALSE,
            Value::from_i48(3),
            context,
            invoke
        )
        .expect("or falsy"),
        Value::from_i48(3)
    );
    assert_eq!(
        run_binary(
            BinaryOp::Or,
            Value::from_i48(4),
            Value::from_i48(3),
            context,
            invoke
        )
        .expect("or truthy"),
        Value::from_i48(4)
    );
    assert_eq!(
        run_binary(
            BinaryOp::NullCoalesce,
            Value::NIL,
            Value::from_i48(7),
            context,
            invoke
        )
        .expect("null coalesce nil"),
        Value::from_i48(7)
    );
    assert_eq!(
        run_binary(
            BinaryOp::NullCoalesce,
            Value::from_i48(0),
            Value::from_i48(7),
            context,
            invoke
        )
        .expect("null coalesce present"),
        Value::from_i48(0)
    );
    assert_eq!(
        ternary_operator(Value::TRUE, Value::from_i48(1), Value::from_i48(2)),
        Value::from_i48(1)
    );
    assert_eq!(
        ternary_operator(Value::FALSE, Value::from_i48(1), Value::from_i48(2)),
        Value::from_i48(2)
    );

    let abc = string_value(context, b"abc");
    let bc = string_value(context, b"bc");
    let empty = string_value(context, b"");
    let z = string_value(context, b"z");
    assert_eq!(
        run_binary(BinaryOp::In, bc, abc, context, invoke).expect("substring"),
        Value::TRUE
    );
    assert_eq!(
        run_binary(BinaryOp::In, empty, abc, context, invoke).expect("empty substring"),
        Value::TRUE
    );
    assert_eq!(
        run_binary(BinaryOp::In, z, abc, context, invoke).expect("missing substring"),
        Value::FALSE
    );
    assert_operator_error(
        run_binary(BinaryOp::In, Value::from_i48(1), abc, context, invoke),
        "Attempt to use 'in' with int and string",
    );
    let mut array_data = [Value::from_i48(1), Value::from_i48(2)];
    let mut array = ObjArray {
        header: GcHeader::new(ObjType::Array, 0),
        data: array_data.as_mut_ptr(),
        len: 2,
        capacity: 2,
        version: 0,
        reserved: 0,
    };
    let array_value = Value::from_obj(
        NonNull::new(&raw mut array.header).expect("non-null"),
        ObjType::Array,
    );
    assert_eq!(
        run_binary(
            BinaryOp::In,
            Value::from_i48(2),
            array_value,
            context,
            invoke
        )
        .expect("array membership"),
        Value::TRUE
    );
    assert_eq!(
        run_binary(
            BinaryOp::In,
            Value::from_f64(2.0),
            array_value,
            context,
            invoke
        )
        .expect("array numeric membership"),
        Value::TRUE
    );
    assert_eq!(
        run_binary(
            BinaryOp::In,
            Value::from_i48(3),
            array_value,
            context,
            invoke
        )
        .expect("array missing membership"),
        Value::FALSE
    );
    let table_value = table_from_entries(
        &[(Value::from_i48(1), Value::from_i48(2))],
        context.alloc,
        context.all_objects,
        0,
    )
    .expect("table membership table");
    assert_eq!(
        run_binary(
            BinaryOp::In,
            Value::from_i48(1),
            table_value,
            context,
            invoke
        )
        .expect("table membership"),
        Value::TRUE
    );
    assert_eq!(
        run_binary(
            BinaryOp::In,
            Value::from_i48(3),
            table_value,
            context,
            invoke
        )
        .expect("table missing membership"),
        Value::FALSE
    );
    assert_operator_error(
        run_binary(BinaryOp::In, Value::NIL, table_value, context, invoke),
        "Invalid table key: nil or NaN",
    );
    assert_operator_error(
        run_binary(
            BinaryOp::In,
            Value::from_i48(1),
            Value::from_i48(2),
            context,
            invoke,
        ),
        "Attempt to use 'in' with int and int",
    );

    assert_eq!(
        run_unary(UnaryOp::Len, abc, context, invoke).expect("string length"),
        Value::from_i48(3)
    );
    assert_eq!(
        run_unary(UnaryOp::Len, array_value, context, invoke).expect("array length"),
        Value::from_i48(2)
    );
    assert_eq!(
        run_unary(UnaryOp::Len, table_value, context, invoke).expect("table length"),
        Value::from_i48(1)
    );
    assert_operator_error(
        run_unary(UnaryOp::Len, Value::from_i48(1), context, invoke),
        "Attempt to get length of int",
    );
    assert_operator_error(
        run_unary(UnaryOp::Len, Value::from_f64(1.0), context, invoke),
        "Attempt to get length of float",
    );
}
