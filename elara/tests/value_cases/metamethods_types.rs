use core::ptr::{NonNull, null_mut};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use elara::ast::{BinaryOp, UnaryOp};
use elara::gc::GcAllocator;
use elara::value::{
    GcHeader, InternPool, MetamethodError, ObjEnum, ObjEnumType, ObjStruct, ObjStructType,
    ObjTable, ObjType, OperatorContext, OperatorError, Value, close_value, table_from_entries,
    tostring_metamethod,
};

use super::operator_support::{assert_operator_error, run_binary, run_unary, string_value};
use super::table_support::{cleanup_objects, function_value};

fn assert_metamethod_error<T: core::fmt::Debug>(result: Result<T, MetamethodError>, message: &str) {
    let error = result.expect_err("expected metamethod error");
    assert_eq!(error.status, elara::status::ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

pub fn check_struct_and_enum_metamethods() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    {
        let mut context = OperatorContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let calls = Rc::new(RefCell::new(Vec::new()));
        let next_result = Rc::new(Cell::new(Value::NIL));
        let mut op_invoke = {
            let calls = Rc::clone(&calls);
            let next_result = Rc::clone(&next_result);
            move |callee: Value, args: &[Value]| -> Result<Value, OperatorError> {
                calls.borrow_mut().push((callee, args.to_vec()));
                Ok(next_result.get())
            }
        };
        let mut meta_invoke = {
            let calls = Rc::clone(&calls);
            let next_result = Rc::clone(&next_result);
            move |callee: Value, args: &[Value]| -> Result<Value, MetamethodError> {
                calls.borrow_mut().push((callee, args.to_vec()));
                Ok(next_result.get())
            }
        };

        let key_add = string_value(&mut context, b"__add");
        let key_len = string_value(&mut context, b"__len");
        let key_tostring = string_value(&mut context, b"__tostring");
        let key_close = string_value(&mut context, b"__close");
        let key_eq = string_value(&mut context, b"__eq");
        let key_lt = string_value(&mut context, b"__lt");

        let mut add_header = GcHeader::new(ObjType::Closure, 0);
        let add_fn = function_value(&mut add_header);
        let mut len_header = GcHeader::new(ObjType::Closure, 0);
        let len_fn = function_value(&mut len_header);
        let mut tostring_header = GcHeader::new(ObjType::Closure, 0);
        let tostring_fn = function_value(&mut tostring_header);
        let mut close_header = GcHeader::new(ObjType::Closure, 0);
        let close_fn = function_value(&mut close_header);
        let mut eq_header = GcHeader::new(ObjType::Closure, 0);
        let eq_fn = function_value(&mut eq_header);
        let mut lt_header = GcHeader::new(ObjType::Closure, 0);
        let lt_fn = function_value(&mut lt_header);

        let methods = table_from_entries(
            &[
                (key_add, add_fn),
                (key_len, len_fn),
                (key_tostring, tostring_fn),
                (key_close, close_fn),
                (key_eq, eq_fn),
                (key_lt, lt_fn),
            ],
            context.alloc,
            context.all_objects,
            0,
        )
        .expect("method table");
        let methods_ptr = methods.as_obj().cast::<ObjTable>();

        let mut struct_type = ObjStructType {
            header: GcHeader::new(ObjType::StructType, 0),
            name: null_mut(),
            fields: null_mut(),
            methods: methods_ptr,
            field_count: 0,
            reserved: [0; 6],
        };
        let mut struct_instance = ObjStruct {
            header: GcHeader::new(ObjType::Struct, 0),
            ty: &raw mut struct_type,
        };
        let struct_value = Value::from_obj(
            NonNull::new(&raw mut struct_instance.header).expect("non-null"),
            ObjType::Struct,
        );
        let mut other_instance = ObjStruct {
            header: GcHeader::new(ObjType::Struct, 0),
            ty: &raw mut struct_type,
        };
        let other_value = Value::from_obj(
            NonNull::new(&raw mut other_instance.header).expect("non-null"),
            ObjType::Struct,
        );

        let mut enum_type = ObjEnumType {
            header: GcHeader::new(ObjType::EnumType, 0),
            name: null_mut(),
            variants: null_mut(),
            methods: methods_ptr,
            variant_count: 0,
            reserved: [0; 6],
        };
        let mut enum_instance = ObjEnum {
            header: GcHeader::new(ObjType::Enum, 0),
            ty: &raw mut enum_type,
            variant: 0,
            reserved: 0,
        };
        let enum_value = Value::from_obj(
            NonNull::new(&raw mut enum_instance.header).expect("non-null"),
            ObjType::Enum,
        );

        next_result.set(Value::from_i48(99));
        assert_eq!(
            run_binary(
                BinaryOp::Add,
                struct_value,
                Value::from_i48(2),
                &mut context,
                &mut op_invoke
            )
            .expect("struct __add"),
            Value::from_i48(99)
        );
        let recorded = calls.borrow().last().expect("__add call").clone();
        assert_eq!(recorded.0, add_fn);
        assert_eq!(recorded.1, vec![struct_value, Value::from_i48(2)]);

        next_result.set(Value::TRUE);
        assert_eq!(
            run_binary(
                BinaryOp::Eq,
                struct_value,
                other_value,
                &mut context,
                &mut op_invoke
            )
            .expect("struct __eq"),
            Value::TRUE
        );
        let recorded = calls.borrow().last().expect("__eq call").clone();
        assert_eq!(recorded.0, eq_fn);
        assert_eq!(recorded.1, vec![struct_value, other_value]);
        next_result.set(Value::TRUE);
        assert_eq!(
            run_binary(
                BinaryOp::Lt,
                struct_value,
                Value::from_i48(5),
                &mut context,
                &mut op_invoke
            )
            .expect("struct __lt"),
            Value::TRUE
        );
        let recorded = calls.borrow().last().expect("__lt call").clone();
        assert_eq!(recorded.0, lt_fn);
        assert_eq!(recorded.1, vec![struct_value, Value::from_i48(5)]);

        next_result.set(Value::from_i48(3));
        assert_eq!(
            run_unary(UnaryOp::Len, struct_value, &mut context, &mut op_invoke)
                .expect("struct __len"),
            Value::from_i48(3)
        );
        next_result.set(Value::from_i48(4));
        assert_eq!(
            run_unary(UnaryOp::Len, enum_value, &mut context, &mut op_invoke).expect("enum __len"),
            Value::from_i48(4)
        );
        next_result.set(Value::TRUE);
        assert_operator_error(
            run_unary(UnaryOp::Len, enum_value, &mut context, &mut op_invoke),
            "__len must return an int",
        );

        let text = string_value(&mut context, b"Value");
        next_result.set(text);
        let result = tostring_metamethod(struct_value, &mut meta_invoke)
            .expect("struct __tostring")
            .expect("metamethod present");
        assert_eq!(result, text);
        let recorded = calls.borrow().last().expect("__tostring call").clone();
        assert_eq!(recorded.0, tostring_fn);
        assert_eq!(recorded.1, vec![struct_value]);
        next_result.set(text);
        let result = tostring_metamethod(enum_value, &mut meta_invoke)
            .expect("enum __tostring")
            .expect("metamethod present");
        assert_eq!(result, text);
        let recorded = calls.borrow().last().expect("enum __tostring call").clone();
        assert_eq!(recorded.0, tostring_fn);
        assert_eq!(recorded.1, vec![enum_value]);
        next_result.set(Value::TRUE);
        assert_metamethod_error(
            tostring_metamethod(struct_value, &mut meta_invoke),
            "__tostring must return a string",
        );
        assert_eq!(
            tostring_metamethod(Value::from_i48(1), &mut meta_invoke).expect("no metamethod"),
            None
        );

        let err = Value::from_i48(7);
        next_result.set(Value::NIL);
        close_value(struct_value, err, &mut meta_invoke).expect("struct __close");
        let recorded = calls.borrow().last().expect("struct __close call").clone();
        assert_eq!(recorded.0, close_fn);
        assert_eq!(recorded.1, vec![struct_value, err]);
        close_value(enum_value, err, &mut meta_invoke).expect("enum __close");
        let recorded = calls.borrow().last().expect("enum __close call").clone();
        assert_eq!(recorded.0, close_fn);
        assert_eq!(recorded.1, vec![enum_value, err]);
        close_value(Value::NIL, err, &mut meta_invoke).expect("nil ignored");
        close_value(Value::FALSE, err, &mut meta_invoke).expect("false ignored");
        assert_metamethod_error(
            close_value(Value::from_i48(1), err, &mut meta_invoke),
            "Variable marked with 'defer' has no '__close' metamethod",
        );
    }
    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
