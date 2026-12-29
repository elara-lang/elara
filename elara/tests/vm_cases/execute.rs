use core::ptr::{NonNull, null_mut};

use elara::compiler::{
    Instruction, OP_ADD, OP_ADDI, OP_ARRAYSPREAD, OP_BAND, OP_BNOT, OP_BOR, OP_BXOR, OP_CALL,
    OP_CALL_ARR, OP_CLOSE, OP_CLOSURE, OP_CONCAT_N, OP_DIV, OP_GETFIELD, OP_GETUPVAL, OP_LEN,
    OP_LOADBOOL, OP_LOADI, OP_LOADK, OP_LOADNIL, OP_MOD, OP_MOVE, OP_MUL, OP_NEWARRAY,
    OP_NEWSTRUCT, OP_NEWTUPLE, OP_NOT, OP_POW, OP_RETURN, OP_SELF, OP_SETFIELD, OP_SETLIST,
    OP_SETUPVAL, OP_SHL, OP_SHR, OP_SUB, OP_UNM, OP_VARARG, ProtoContext, UpvalDesc,
};
use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{
    FieldDesc, GcHeader, InternPool, ObjString, ObjStructType, ObjTable, ObjTuple, ObjType, Value,
    table_set_metatable,
};
use elara::vm::{RaisedError, Vm};

use super::support::{build_proto, cleanup_vm_objects, intern, span, string_constant};

fn native_sum(_vm: &mut Vm<'_>, args: &[Value], data: usize) -> Result<Value, RaisedError> {
    let mut total = data as i64;
    for arg in args {
        if let Some(integer) = arg.to_i64() {
            total = total.wrapping_add(integer);
        }
    }
    Ok(Value::from_i48(total))
}

fn native_length(_vm: &mut Vm<'_>, _args: &[Value], data: usize) -> Result<Value, RaisedError> {
    Ok(Value::from_i48(data as i64))
}

fn native_neg(_vm: &mut Vm<'_>, _args: &[Value], data: usize) -> Result<Value, RaisedError> {
    Ok(Value::from_i48(-(data as i64)))
}

fn tuple_values(value: Value) -> Vec<Value> {
    assert!(value.is_obj_type(ObjType::Tuple), "expected tuple");
    // SAFETY: The value tag was verified as ObjType::Tuple.
    unsafe { (*value.as_obj().cast::<ObjTuple>()).values().to_vec() }
}

fn string_bytes(value: Value) -> Vec<u8> {
    assert!(value.is_obj_type(ObjType::String), "expected string");
    // SAFETY: The value tag was verified as ObjType::String.
    unsafe { (*value.as_obj().cast::<ObjString>()).as_bytes().to_vec() }
}

fn string(pointer: Value) -> *mut ObjString {
    pointer.as_obj().cast::<ObjString>()
}

pub fn vm_executes_calls_returns_tuples_spread_variadics_methods_and_metamethods() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);

    let (x_name, point_name, inc_key, add_key, len_key, unm_key) = {
        let mut context = ProtoContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let x = intern(&mut context, b"x");
        let point = intern(&mut context, b"Point");
        let inc = intern(&mut context, b"inc");
        let add = intern(&mut context, b"__add");
        let len = intern(&mut context, b"__len");
        let unm = intern(&mut context, b"__unm");
        (string(x), string(point), inc, add, len, unm)
    };
    let mut field_descs = [FieldDesc::new(x_name, null_mut())];
    let mut point_type = ObjStructType {
        header: GcHeader::new(ObjType::StructType, 0),
        name: point_name,
        fields: field_descs.as_mut_ptr(),
        methods: null_mut(),
        field_count: 1,
        reserved: [0; 6],
    };
    let point_type_value = Value::from_obj(
        NonNull::new(&raw mut point_type.header).expect("non-null"),
        ObjType::StructType,
    );

    let (
        arith_proto,
        string_proto,
        outer_proto,
        variadic_proto,
        spread_proto,
        method_proto,
        method_call_proto,
        meta_proto,
    ) = {
        let mut context = ProtoContext::new(&mut alloc, &mut all_objects, &mut pool, 0);

        let arith_proto = build_proto(
            "arith",
            |builder, _| {
                builder.max_stack_size = 24;
                let instructions = [
                    Instruction::make_asbx(OP_LOADI, 0, 10),
                    Instruction::make_asbx(OP_LOADI, 1, 3),
                    Instruction::make_abc(OP_ADDI, 2, 0, 5),
                    Instruction::make_abc(OP_MOVE, 3, 2, 0),
                    Instruction::make_abc(OP_ADD, 4, 2, 1),
                    Instruction::make_abc(OP_SUB, 5, 4, 1),
                    Instruction::make_abc(OP_MUL, 6, 5, 0),
                    Instruction::make_abc(OP_DIV, 7, 6, 0),
                    Instruction::make_asbx(OP_LOADI, 20, 7),
                    Instruction::make_abc(OP_MOD, 8, 4, 20),
                    Instruction::make_abc(OP_POW, 9, 1, 1),
                    Instruction::make_abc(OP_BAND, 10, 0, 1),
                    Instruction::make_abc(OP_BOR, 11, 0, 1),
                    Instruction::make_abc(OP_BXOR, 12, 0, 1),
                    Instruction::make_asbx(OP_LOADI, 21, 2),
                    Instruction::make_abc(OP_SHL, 13, 1, 21),
                    Instruction::make_abc(OP_SHR, 14, 0, 21),
                    Instruction::make_abc(OP_BNOT, 15, 1, 0),
                    Instruction::make_abc(OP_UNM, 16, 0, 0),
                    Instruction::make_abc(OP_NEWTUPLE, 22, 0, 17),
                    Instruction::make_abc(OP_RETURN, 22, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let string_proto = build_proto(
            "strings",
            |builder, context| {
                builder.max_stack_size = 8;
                assert_eq!(string_constant(builder, context, "abc"), 0);
                assert_eq!(string_constant(builder, context, "def"), 1);
                let instructions = [
                    Instruction::make_abx(OP_LOADK, 0, 0),
                    Instruction::make_abx(OP_LOADK, 1, 1),
                    Instruction::make_abc(OP_CONCAT_N, 2, 0, 2),
                    Instruction::make_abc(OP_LEN, 3, 2, 0),
                    Instruction::make_abc(OP_NOT, 4, 3, 0),
                    Instruction::make_abc(OP_LOADBOOL, 5, 1, 0),
                    Instruction::make_abc(OP_LOADNIL, 6, 1, 0),
                    Instruction::make_abc(OP_NEWTUPLE, 7, 2, 5),
                    Instruction::make_abc(OP_RETURN, 7, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let inner_proto = build_proto(
            "inner",
            |builder, _| {
                builder.max_stack_size = 3;
                builder
                    .add_upvalue(
                        UpvalDesc {
                            index: 0,
                            is_local: 1,
                            is_const: 0,
                            reserved: 0,
                        },
                        span(),
                    )
                    .expect("upvalue");
                let instructions = [
                    Instruction::make_abc(OP_GETUPVAL, 0, 0, 0),
                    Instruction::make_abc(OP_ADDI, 0, 0, 1),
                    Instruction::make_abc(OP_SETUPVAL, 0, 0, 0),
                    Instruction::make_abc(OP_RETURN, 0, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let outer_proto = build_proto(
            "outer",
            |builder, _| {
                builder.max_stack_size = 5;
                builder
                    .add_child_proto(inner_proto, span())
                    .expect("child proto");
                let instructions = [
                    Instruction::make_asbx(OP_LOADI, 0, 40),
                    Instruction::make_abx(OP_CLOSURE, 1, 0),
                    Instruction::make_abx(OP_CLOSURE, 2, 0),
                    Instruction::make_abx(OP_CLOSURE, 3, 0),
                    Instruction::make_abc(OP_CALL, 1, 1, 1),
                    Instruction::make_abc(OP_CALL, 2, 1, 1),
                    Instruction::make_abc(OP_CLOSE, 0, 0, 0),
                    Instruction::make_abc(OP_CALL, 3, 1, 1),
                    Instruction::make_abc(OP_RETURN, 3, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let variadic_proto = build_proto(
            "variadic",
            |builder, _| {
                builder.num_params = 1;
                builder.is_vararg = true;
                builder.max_stack_size = 4;
                let instructions = [
                    Instruction::make_abc(OP_VARARG, 1, 0, 0),
                    Instruction::make_abc(OP_LEN, 2, 1, 0),
                    Instruction::make_abc(OP_ADD, 3, 0, 2),
                    Instruction::make_abc(OP_RETURN, 3, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let spread_proto = build_proto(
            "spread",
            |builder, _| {
                builder.num_params = 1;
                builder.max_stack_size = 8;
                let instructions = [
                    Instruction::make_abc(OP_NEWARRAY, 1, 0, 0),
                    Instruction::make_asbx(OP_LOADI, 2, 1),
                    Instruction::make_abc(OP_SETLIST, 1, 1, 2),
                    Instruction::make_abc(OP_NEWARRAY, 3, 0, 0),
                    Instruction::make_asbx(OP_LOADI, 4, 2),
                    Instruction::make_asbx(OP_LOADI, 5, 3),
                    Instruction::make_abc(OP_SETLIST, 3, 2, 4),
                    Instruction::make_abc(OP_ARRAYSPREAD, 1, 3, 0),
                    Instruction::make_abc(OP_CALL_ARR, 0, 1, 1),
                    Instruction::make_abc(OP_RETURN, 0, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let method_proto = build_proto(
            "shift",
            |builder, context| {
                builder.num_params = 2;
                builder.max_stack_size = 4;
                assert_eq!(string_constant(builder, context, "x"), 0);
                let instructions = [
                    Instruction::make_abc(OP_GETFIELD, 2, 0, 0),
                    Instruction::make_abc(OP_ADD, 3, 2, 1),
                    Instruction::make_abc(OP_RETURN, 3, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let method_call_proto = build_proto(
            "method_call",
            |builder, context| {
                builder.max_stack_size = 6;
                assert_eq!(
                    builder
                        .add_constant(point_type_value, span())
                        .expect("type constant"),
                    0
                );
                assert_eq!(string_constant(builder, context, "x"), 1);
                assert_eq!(string_constant(builder, context, "inc"), 2);
                let instructions = [
                    Instruction::make_abx(OP_NEWSTRUCT, 0, 0),
                    Instruction::make_asbx(OP_LOADI, 1, 5),
                    Instruction::make_abc(OP_SETFIELD, 0, 1, 1),
                    Instruction::make_asbx(OP_LOADI, 5, 7),
                    Instruction::make_abc(OP_SELF, 3, 0, 2),
                    Instruction::make_abc(OP_CALL, 3, 3, 1),
                    Instruction::make_abc(OP_RETURN, 3, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let meta_proto = build_proto(
            "meta",
            |builder, _| {
                builder.num_params = 2;
                builder.max_stack_size = 6;
                let instructions = [
                    Instruction::make_abc(OP_ADD, 2, 0, 1),
                    Instruction::make_abc(OP_LEN, 3, 0, 0),
                    Instruction::make_abc(OP_UNM, 4, 0, 0),
                    Instruction::make_abc(OP_NEWTUPLE, 5, 2, 3),
                    Instruction::make_abc(OP_RETURN, 5, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        (
            arith_proto,
            string_proto,
            outer_proto,
            variadic_proto,
            spread_proto,
            method_proto,
            method_call_proto,
            meta_proto,
        )
    };

    {
        let mut vm = Vm::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let arith = vm.new_closure(arith_proto).expect("arith closure");
        let result = vm.execute(arith, &[]).expect("arith execute");
        let values = tuple_values(result);
        assert_eq!(values.len(), 17);
        assert_eq!(
            values,
            vec![
                Value::from_i48(10),
                Value::from_i48(3),
                Value::from_i48(15),
                Value::from_i48(15),
                Value::from_i48(18),
                Value::from_i48(15),
                Value::from_i48(150),
                Value::from_f64(15.0),
                Value::from_i48(4),
                Value::from_f64(27.0),
                Value::from_i48(2),
                Value::from_i48(11),
                Value::from_i48(9),
                Value::from_i48(12),
                Value::from_i48(2),
                Value::from_i48(-4),
                Value::from_i48(-10),
            ]
        );

        let strings = vm.new_closure(string_proto).expect("string closure");
        let result = vm.execute(strings, &[]).expect("string execute");
        let values = tuple_values(result);
        assert_eq!(string_bytes(values[0]), b"abcdef");
        assert_eq!(values[1], Value::from_i48(6));
        assert_eq!(values[2], Value::FALSE);
        assert_eq!(values[3], Value::TRUE);
        assert_eq!(values[4], Value::NIL);

        let outer = vm.new_closure(outer_proto).expect("outer closure");
        assert_eq!(
            vm.execute(outer, &[]).expect("closure execute"),
            Value::from_i48(43)
        );

        let variadic = vm.new_closure(variadic_proto).expect("variadic closure");
        assert_eq!(
            vm.execute(
                variadic,
                &[
                    Value::from_i48(10),
                    Value::from_i48(1),
                    Value::from_i48(2),
                    Value::from_i48(3),
                ]
            )
            .expect("variadic execute"),
            Value::from_i48(13)
        );

        let sum_native = vm.new_native("sum", native_sum, 0).expect("sum native");
        let spread = vm.new_closure(spread_proto).expect("spread closure");
        assert_eq!(
            vm.execute(spread, &[sum_native]).expect("spread execute"),
            Value::from_i48(6)
        );

        let method_closure = vm.new_closure(method_proto).expect("method closure");
        let methods = vm
            .new_table(&[(inc_key, method_closure)])
            .expect("methods table");
        // SAFETY: `point_type_value` references the live stack descriptor above.
        unsafe {
            (*point_type_value.as_obj().cast::<ObjStructType>()).methods =
                methods.as_obj().cast::<ObjTable>();
        }
        let method_call = vm
            .new_closure(method_call_proto)
            .expect("method call closure");
        assert_eq!(
            vm.execute(method_call, &[]).expect("method execute"),
            Value::from_i48(12)
        );

        let add_native = vm
            .new_native("__add", native_sum, 100)
            .expect("__add native");
        let len_native = vm
            .new_native("__len", native_length, 42)
            .expect("__len native");
        let unm_native = vm.new_native("__unm", native_neg, 7).expect("__unm native");
        let metatable = vm
            .new_table(&[
                (add_key, add_native),
                (len_key, len_native),
                (unm_key, unm_native),
            ])
            .expect("metatable");
        let target = vm.new_table(&[]).expect("target table");
        table_set_metatable(target, metatable).expect("set metatable");
        let meta = vm.new_closure(meta_proto).expect("meta closure");
        let result = vm
            .execute(meta, &[target, Value::from_i48(5)])
            .expect("meta execute");
        assert_eq!(
            tuple_values(result),
            vec![
                Value::from_i48(105),
                Value::from_i48(42),
                Value::from_i48(-7),
            ]
        );

        let error = vm
            .execute(Value::from_i48(1), &[])
            .expect_err("non-callable");
        assert_eq!(error.status, ElaraStatus::ErrRuntime);
        assert_eq!(error.message, "Attempt to call a non-function value (int)");
    }

    cleanup_vm_objects(&mut alloc, all_objects, &mut pool);
}
