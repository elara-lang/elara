use core::ptr::null_mut;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use elara::ast::{BinaryOp, UnaryOp};
use elara::gc::GcAllocator;
use elara::value::{
    GcHeader, InternPool, ObjType, OperatorContext, OperatorError, Value, table_from_entries,
    table_set_metatable,
};

use super::operator_support::{assert_operator_error, run_binary, run_unary, string_value};
use super::table_support::{cleanup_objects, function_value};

pub fn check_operator_metamethods() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    {
        let mut context = OperatorContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let calls = Rc::new(RefCell::new(Vec::new()));
        let next_result = Rc::new(Cell::new(Value::NIL));
        let mut invoke = {
            let calls = Rc::clone(&calls);
            let next_result = Rc::clone(&next_result);
            move |callee: Value, args: &[Value]| -> Result<Value, OperatorError> {
                calls.borrow_mut().push((callee, args.to_vec()));
                Ok(next_result.get())
            }
        };

        let mut add_fn_header = GcHeader::new(ObjType::Closure, 0);
        let add_fn = function_value(&mut add_fn_header);
        let mut unm_fn_header = GcHeader::new(ObjType::Closure, 0);
        let unm_fn = function_value(&mut unm_fn_header);
        let mut lt_fn_header = GcHeader::new(ObjType::Closure, 0);
        let lt_fn = function_value(&mut lt_fn_header);
        let mut eq_fn_header = GcHeader::new(ObjType::Closure, 0);
        let eq_fn = function_value(&mut eq_fn_header);
        let mut len_fn_header = GcHeader::new(ObjType::Closure, 0);
        let len_fn = function_value(&mut len_fn_header);

        let key_add = string_value(&mut context, b"__add");
        let key_unm = string_value(&mut context, b"__unm");
        let key_lt = string_value(&mut context, b"__lt");
        let key_eq = string_value(&mut context, b"__eq");
        let key_len = string_value(&mut context, b"__len");
        let key_a = string_value(&mut context, b"a");

        let meta_add =
            table_from_entries(&[(key_add, add_fn)], context.alloc, context.all_objects, 0)
                .expect("add metatable");
        let left =
            table_from_entries(&[], context.alloc, context.all_objects, 0).expect("left table");
        table_set_metatable(left, meta_add).expect("set add meta");
        next_result.set(Value::from_i48(99));
        assert_eq!(
            run_binary(
                BinaryOp::Add,
                left,
                Value::from_i48(2),
                &mut context,
                &mut invoke
            )
            .expect("__add left"),
            Value::from_i48(99)
        );
        let recorded = calls.borrow().last().expect("__add call").clone();
        assert_eq!(recorded.0, add_fn);
        assert_eq!(recorded.1, vec![left, Value::from_i48(2)]);

        let meta_add_right =
            table_from_entries(&[(key_add, add_fn)], context.alloc, context.all_objects, 0)
                .expect("right add metatable");
        let right =
            table_from_entries(&[], context.alloc, context.all_objects, 0).expect("right table");
        table_set_metatable(right, meta_add_right).expect("set right add meta");
        next_result.set(Value::from_i48(88));
        assert_eq!(
            run_binary(
                BinaryOp::Add,
                Value::from_i48(2),
                right,
                &mut context,
                &mut invoke
            )
            .expect("__add right"),
            Value::from_i48(88)
        );
        let recorded = calls.borrow().last().expect("__add right call").clone();
        assert_eq!(recorded.0, add_fn);
        assert_eq!(recorded.1, vec![Value::from_i48(2), right]);

        let plain =
            table_from_entries(&[], context.alloc, context.all_objects, 0).expect("plain table");
        assert_operator_error(
            run_binary(
                BinaryOp::Add,
                plain,
                Value::from_i48(2),
                &mut context,
                &mut invoke,
            ),
            "Attempt to perform '+' on table and int",
        );

        let meta_unm =
            table_from_entries(&[(key_unm, unm_fn)], context.alloc, context.all_objects, 0)
                .expect("unm metatable");
        let neg_table =
            table_from_entries(&[], context.alloc, context.all_objects, 0).expect("neg table");
        table_set_metatable(neg_table, meta_unm).expect("set unm meta");
        next_result.set(Value::from_i48(-7));
        assert_eq!(
            run_unary(UnaryOp::Neg, neg_table, &mut context, &mut invoke).expect("__unm"),
            Value::from_i48(-7)
        );
        let recorded = calls.borrow().last().expect("__unm call").clone();
        assert_eq!(recorded.0, unm_fn);
        assert_eq!(recorded.1, vec![neg_table]);
        assert_operator_error(
            run_unary(UnaryOp::Neg, plain, &mut context, &mut invoke),
            "Attempt to perform '-' on table",
        );

        let meta_lt = table_from_entries(&[(key_lt, lt_fn)], context.alloc, context.all_objects, 0)
            .expect("lt metatable");
        let lt_table =
            table_from_entries(&[], context.alloc, context.all_objects, 0).expect("lt table");
        table_set_metatable(lt_table, meta_lt).expect("set lt meta");
        next_result.set(Value::TRUE);
        assert_eq!(
            run_binary(
                BinaryOp::Lt,
                lt_table,
                Value::from_i48(5),
                &mut context,
                &mut invoke
            )
            .expect("__lt"),
            Value::TRUE
        );
        let recorded = calls.borrow().last().expect("__lt call").clone();
        assert_eq!(recorded.0, lt_fn);
        assert_eq!(recorded.1, vec![lt_table, Value::from_i48(5)]);
        next_result.set(Value::FALSE);
        assert_eq!(
            run_binary(
                BinaryOp::Gt,
                Value::from_i48(5),
                lt_table,
                &mut context,
                &mut invoke
            )
            .expect("__lt reversed"),
            Value::FALSE
        );
        let recorded = calls.borrow().last().expect("__lt reversed call").clone();
        assert_eq!(recorded.1, vec![lt_table, Value::from_i48(5)]);

        next_result.set(Value::FALSE);
        assert_eq!(
            run_binary(
                BinaryOp::Le,
                lt_table,
                Value::from_i48(5),
                &mut context,
                &mut invoke
            )
            .expect("__le via __lt fallback"),
            Value::TRUE
        );
        let recorded = calls.borrow().last().expect("__le fallback call").clone();
        assert_eq!(recorded.1, vec![Value::from_i48(5), lt_table]);

        assert_operator_error(
            run_binary(
                BinaryOp::Lt,
                plain,
                Value::from_i48(5),
                &mut context,
                &mut invoke,
            ),
            "Attempt to compare table and int",
        );

        let meta_eq = table_from_entries(&[(key_eq, eq_fn)], context.alloc, context.all_objects, 0)
            .expect("eq metatable");
        let left_eq = table_from_entries(
            &[(key_a, Value::from_i48(1))],
            context.alloc,
            context.all_objects,
            0,
        )
        .expect("left eq table");
        let right_eq = table_from_entries(
            &[(key_a, Value::from_i48(1))],
            context.alloc,
            context.all_objects,
            0,
        )
        .expect("right eq table");
        table_set_metatable(left_eq, meta_eq).expect("set eq meta");
        next_result.set(Value::TRUE);
        assert_eq!(
            run_binary(BinaryOp::Eq, left_eq, right_eq, &mut context, &mut invoke)
                .expect("__eq true"),
            Value::TRUE
        );
        let recorded = calls.borrow().last().expect("__eq call").clone();
        assert_eq!(recorded.0, eq_fn);
        assert_eq!(recorded.1, vec![left_eq, right_eq]);
        next_result.set(Value::FALSE);
        assert_eq!(
            run_binary(BinaryOp::Eq, left_eq, right_eq, &mut context, &mut invoke)
                .expect("__eq false"),
            Value::FALSE
        );
        let call_count = calls.borrow().len();
        assert_eq!(
            run_binary(
                BinaryOp::Eq,
                left_eq,
                Value::from_i48(1),
                &mut context,
                &mut invoke,
            )
            .expect("table vs int equality"),
            Value::FALSE
        );
        assert_eq!(calls.borrow().len(), call_count);

        let meta_len =
            table_from_entries(&[(key_len, len_fn)], context.alloc, context.all_objects, 0)
                .expect("len metatable");
        let len_table =
            table_from_entries(&[], context.alloc, context.all_objects, 0).expect("len table");
        table_set_metatable(len_table, meta_len).expect("set len meta");
        next_result.set(Value::from_i48(42));
        assert_eq!(
            run_unary(UnaryOp::Len, len_table, &mut context, &mut invoke).expect("__len"),
            Value::from_i48(42)
        );
        let recorded = calls.borrow().last().expect("__len call").clone();
        assert_eq!(recorded.0, len_fn);
        assert_eq!(recorded.1, vec![len_table]);
        next_result.set(Value::TRUE);
        assert_operator_error(
            run_unary(UnaryOp::Len, len_table, &mut context, &mut invoke),
            "__len must return an int",
        );
    }
    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
