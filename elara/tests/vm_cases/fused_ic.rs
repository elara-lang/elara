use core::ptr::{NonNull, null_mut};

use elara::compiler::{
    ConstValue, Instruction, OP_CALL, OP_COALESCE, OP_EQ, OP_EQI, OP_GETFIELD, OP_IN, OP_JMP,
    OP_LE, OP_LEI, OP_LOADI, OP_LOADNIL, OP_LT, OP_LTI, OP_NEWARRAY, OP_NEWTABLE, OP_NEWTUPLE,
    OP_NOP, OP_RETURN, OP_SELF, OP_SETFIELD, OP_SETLIST, OP_TEST, OP_TESTSET, ProtoBuilder,
    ProtoContext,
};
use elara::gc::GcAllocator;
use elara::value::{
    FieldDesc, GcHeader, InternPool, ObjStruct, ObjStructType, ObjTable, ObjTuple, ObjType,
    TABLE_FLAG_FROZEN, Value, table_set,
};
use elara::vm::{RaisedError, Vm};

use super::support::{build_proto, cleanup_vm_objects, intern, span, string_constant};

fn native_value(_vm: &mut Vm<'_>, _args: &[Value], data: usize) -> Result<Value, RaisedError> {
    Ok(Value::from_i48(data as i64))
}

fn emit_conditional_result(
    builder: &mut ProtoBuilder,
    condition: Instruction,
    result_register: u8,
) {
    builder.emit(condition, 1);
    builder.emit(Instruction::make_sj(OP_JMP, 2), 1);
    builder.emit(Instruction::make_asbx(OP_LOADI, result_register, 1), 1);
    builder.emit(Instruction::make_sj(OP_JMP, 1), 1);
    builder.emit(Instruction::make_asbx(OP_LOADI, result_register, 0), 1);
}

fn tuple_values(value: Value) -> Vec<Value> {
    assert!(value.is_obj_type(ObjType::Tuple), "expected tuple");
    // SAFETY: The value tag was verified as ObjType::Tuple.
    unsafe { (*value.as_obj().cast::<ObjTuple>()).values().to_vec() }
}

fn string(value: Value) -> *mut elara::value::ObjString {
    value.as_obj().cast::<elara::value::ObjString>()
}

pub fn vm_fused_branches_and_inline_caches_produce_correct_results_on_mutation() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);

    let key_m = {
        let mut context = ProtoContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        intern(&mut context, b"m")
    };

    let (fused_proto, rk_proto, dispatch_proto, table_ic_proto, field_ic_proto, method_ic_proto) = {
        let mut context = ProtoContext::new(&mut alloc, &mut all_objects, &mut pool, 0);

        let fused_proto = build_proto(
            "fused",
            |builder, _| {
                builder.max_stack_size = 36;
                let setup = [
                    Instruction::make_asbx(OP_LOADI, 0, 5),
                    Instruction::make_asbx(OP_LOADI, 1, 5),
                    Instruction::make_asbx(OP_LOADI, 2, 10),
                    Instruction::make_abc(OP_LOADNIL, 3, 1, 0),
                    Instruction::make_asbx(OP_LOADI, 4, 42),
                    Instruction::make_abc(OP_LOADNIL, 5, 1, 0),
                    Instruction::make_asbx(OP_LOADI, 6, 33),
                ];
                for instruction in setup {
                    builder.emit(instruction, 1);
                }
                emit_conditional_result(builder, Instruction::make_abc(OP_EQ, 0, 0, 1), 20);
                emit_conditional_result(builder, Instruction::make_abc(OP_LT, 0, 0, 2), 21);
                emit_conditional_result(builder, Instruction::make_abc(OP_LE, 0, 2, 0), 22);
                emit_conditional_result(builder, Instruction::make_abc(OP_EQI, 0, 0, 5), 23);
                emit_conditional_result(builder, Instruction::make_abc(OP_LTI, 0, 2, 11), 24);
                emit_conditional_result(builder, Instruction::make_abc(OP_LEI, 0, 2, 9), 25);
                emit_conditional_result(builder, Instruction::make_abc(OP_TEST, 0, 0, 0), 26);
                emit_conditional_result(builder, Instruction::make_abc(OP_TEST, 3, 0, 0), 27);
                builder.emit(Instruction::make_abc(OP_TESTSET, 28, 4, 1), 1);
                builder.emit(Instruction::make_sj(OP_JMP, 1), 1);
                builder.emit(Instruction::make_asbx(OP_LOADI, 28, 0), 1);
                builder.emit(Instruction::make_abc(OP_COALESCE, 29, 5, 0), 1);
                builder.emit(Instruction::make_sj(OP_JMP, 1), 1);
                builder.emit(Instruction::make_asbx(OP_LOADI, 29, 77), 1);
                builder.emit(Instruction::make_abc(OP_COALESCE, 30, 6, 0), 1);
                builder.emit(Instruction::make_sj(OP_JMP, 1), 1);
                builder.emit(Instruction::make_asbx(OP_LOADI, 30, 0), 1);
                builder.emit(Instruction::make_asbx(OP_LOADI, 31, 1), 1);
                builder.emit(Instruction::make_sj(OP_JMP, 1), 1);
                builder.emit(Instruction::make_asbx(OP_LOADI, 31, 99), 1);
                builder.emit(Instruction::make_abc(OP_NEWTUPLE, 32, 20, 12), 1);
                builder.emit(Instruction::make_abc(OP_RETURN, 32, 1, 0), 1);
            },
            &mut context,
        );

        let rk_proto = build_proto(
            "rk_fused",
            |builder, context| {
                builder.max_stack_size = 3;
                assert_eq!(
                    builder
                        .add_constant_value(context, ConstValue::Int(5), span())
                        .expect("int constant"),
                    0
                );
                builder.emit(Instruction::make_asbx(OP_LOADI, 0, 5), 1);
                emit_conditional_result(builder, Instruction::make_abc(OP_EQ, 0, 0, 0x80), 1);
                builder.emit(Instruction::make_abc(OP_RETURN, 1, 1, 0), 1);
            },
            &mut context,
        );

        let dispatch_proto = build_proto(
            "dispatch",
            |builder, _| {
                builder.max_stack_size = 5;
                let instructions = [
                    Instruction::make_abc(OP_NEWARRAY, 0, 0, 0),
                    Instruction::make_asbx(OP_LOADI, 1, 7),
                    Instruction::make_abc(OP_SETLIST, 0, 1, 1),
                    Instruction::make_asbx(OP_LOADI, 2, 7),
                    Instruction::make_abc(OP_IN, 3, 2, 0),
                    Instruction::make_abc(OP_NOP, 0, 0, 0),
                    Instruction::make_abc(OP_RETURN, 3, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let table_ic_proto = build_proto(
            "table_ic",
            |builder, context| {
                builder.max_stack_size = 16;
                for (index, key) in ["a", "b", "c", "d", "e", "f", "g"].iter().enumerate() {
                    assert_eq!(string_constant(builder, context, key), index as u16);
                }
                let mut instructions = vec![
                    Instruction::make_abc(OP_NEWTABLE, 0, 0, 0),
                    Instruction::make_asbx(OP_LOADI, 1, 10),
                    Instruction::make_abc(OP_SETFIELD, 0, 0, 1),
                    Instruction::make_abc(OP_GETFIELD, 10, 0, 0),
                    Instruction::make_asbx(OP_LOADI, 2, 20),
                    Instruction::make_abc(OP_SETFIELD, 0, 0, 2),
                    Instruction::make_abc(OP_GETFIELD, 11, 0, 0),
                ];
                for index in 1..=6u8 {
                    instructions.push(Instruction::make_abc(OP_SETFIELD, 0, index, 2));
                }
                instructions.extend([
                    Instruction::make_abc(OP_SETFIELD, 0, 0, 1),
                    Instruction::make_abc(OP_GETFIELD, 12, 0, 0),
                    Instruction::make_abc(OP_NEWTUPLE, 13, 10, 3),
                    Instruction::make_abc(OP_RETURN, 13, 1, 0),
                ]);
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let field_ic_proto = build_proto(
            "field_ic",
            |builder, context| {
                builder.num_params = 1;
                builder.max_stack_size = 3;
                assert_eq!(string_constant(builder, context, "a"), 0);
                builder.emit(Instruction::make_abc(OP_GETFIELD, 1, 0, 0), 1);
                builder.emit(Instruction::make_abc(OP_RETURN, 1, 1, 0), 1);
            },
            &mut context,
        );

        let method_ic_proto = build_proto(
            "method_ic",
            |builder, context| {
                builder.num_params = 1;
                builder.max_stack_size = 4;
                assert_eq!(string_constant(builder, context, "m"), 0);
                builder.emit(Instruction::make_abc(OP_SELF, 1, 0, 0), 1);
                builder.emit(Instruction::make_abc(OP_CALL, 1, 2, 1), 1);
                builder.emit(Instruction::make_abc(OP_RETURN, 1, 1, 0), 1);
            },
            &mut context,
        );

        (
            fused_proto,
            rk_proto,
            dispatch_proto,
            table_ic_proto,
            field_ic_proto,
            method_ic_proto,
        )
    };

    {
        let mut vm = Vm::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let fused = vm.new_closure(fused_proto).expect("fused closure");
        let result = vm.execute(fused, &[]).expect("fused execute");
        assert_eq!(
            tuple_values(result),
            vec![
                Value::from_i48(1),
                Value::from_i48(1),
                Value::from_i48(0),
                Value::from_i48(1),
                Value::from_i48(1),
                Value::from_i48(0),
                Value::from_i48(1),
                Value::from_i48(0),
                Value::from_i48(42),
                Value::from_i48(77),
                Value::from_i48(33),
                Value::from_i48(1),
            ]
        );

        let rk_fused = vm.new_closure(rk_proto).expect("rk fused closure");
        assert_eq!(
            vm.execute(rk_fused, &[]).expect("RK fused branch"),
            Value::from_i48(1)
        );

        let dispatch = vm.new_closure(dispatch_proto).expect("dispatch closure");
        assert_eq!(
            vm.execute(dispatch, &[])
                .expect("OP_IN and OP_NOP dispatch"),
            Value::TRUE
        );

        let table_ic = vm.new_closure(table_ic_proto).expect("table ic closure");
        let result = vm.execute(table_ic, &[]).expect("table ic execute");
        assert_eq!(
            tuple_values(result),
            vec![
                Value::from_i48(10),
                Value::from_i48(20),
                Value::from_i48(10),
            ]
        );
        // SAFETY: The prototype is live while the VM is borrowed in this scope.
        let table_slots = unsafe { &*(*table_ic_proto).ic_slots.add(3) };
        assert_ne!(*table_slots, 0, "GETFIELD must populate its cache slot");

        let field_ic = vm.new_closure(field_ic_proto).expect("field ic closure");
        let field_result = vm.execute(field_ic, &[Value::from_i48(1)]);
        assert!(field_result.is_err(), "non-field receiver must fail");
        let table = vm.new_table(&[]).expect("table");
        let key_a_value = vm.new_string(b"a").expect("key a");
        vm_call_table_set(&mut vm, table, key_a_value, Value::from_i48(10));
        let first = vm.execute(field_ic, &[table]).expect("table field read");
        assert_eq!(first, Value::from_i48(10));
        // Insert enough keys to force a rehash and invalidate the cached bucket.
        for index in 0..8 {
            let key = vm
                .new_string(format!("k{index}").as_bytes())
                .expect("extra key");
            vm_call_table_set(&mut vm, table, key, Value::from_i48(index));
        }
        vm_call_table_set(&mut vm, table, key_a_value, Value::from_i48(20));
        let second = vm.execute(field_ic, &[table]).expect("mutated table read");
        assert_eq!(second, Value::from_i48(20));
        // SAFETY: The prototype is live while the VM is borrowed in this scope.
        assert_ne!(
            unsafe { *(*field_ic_proto).ic_slots.add(0) },
            0,
            "field cache slot must be populated"
        );
        vm_call_table_set(&mut vm, table, key_a_value, Value::NIL);
        assert_eq!(
            vm.execute(field_ic, &[table])
                .expect("deleted table key read"),
            Value::NIL
        );
        // SAFETY: The prototype is live while the VM is borrowed in this scope.
        assert_eq!(
            unsafe { *(*field_ic_proto).ic_slots.add(0) },
            0,
            "deleted key must invalidate the cache"
        );
        vm_call_table_set(&mut vm, table, key_a_value, Value::from_i48(30));
        assert_eq!(
            vm.execute(field_ic, &[table])
                .expect("reinserted table read"),
            Value::from_i48(30)
        );

        let field_names = [
            vm.new_string(b"a").expect("field a"),
            vm.new_string(b"b").expect("field b"),
        ];
        let mut fields = [
            FieldDesc::new(string(field_names[0]), null_mut()),
            FieldDesc::new(string(field_names[1]), null_mut()),
        ];
        let mut type_a = ObjStructType {
            header: GcHeader::new(ObjType::StructType, 0),
            name: null_mut(),
            fields: fields.as_mut_ptr(),
            methods: null_mut(),
            field_count: 2,
            reserved: [0; 6],
        };
        let mut fields_b = [
            FieldDesc::new(string(field_names[1]), null_mut()),
            FieldDesc::new(string(field_names[0]), null_mut()),
        ];
        let mut type_b = ObjStructType {
            header: GcHeader::new(ObjType::StructType, 0),
            name: null_mut(),
            fields: fields_b.as_mut_ptr(),
            methods: null_mut(),
            field_count: 2,
            reserved: [0; 6],
        };
        let instance_a = make_struct(
            &mut vm,
            &mut type_a,
            &[Value::from_i48(10), Value::from_i48(1)],
        );
        let instance_b = make_struct(
            &mut vm,
            &mut type_b,
            &[Value::from_i48(2), Value::from_i48(20)],
        );
        assert_eq!(
            vm.execute(field_ic, &[instance_a]).expect("struct A read"),
            Value::from_i48(10)
        );
        assert_eq!(
            vm.execute(field_ic, &[instance_b]).expect("struct B read"),
            Value::from_i48(20)
        );
        // SAFETY: The value tag was verified as ObjType::Struct and field 0 exists.
        unsafe {
            (*instance_a.as_obj().cast::<ObjStruct>()).fields_mut()[0] = Value::from_i48(77);
        }
        assert_eq!(
            vm.execute(field_ic, &[instance_a])
                .expect("mutated struct read"),
            Value::from_i48(77)
        );

        let old_method = vm.new_native("m", native_value, 1).expect("old method");
        let methods = vm.new_table(&[(key_m, old_method)]).expect("methods table");
        let field_desc_empty: [FieldDesc; 0] = [];
        let mut type_method = ObjStructType {
            header: GcHeader::new(ObjType::StructType, 0),
            name: null_mut(),
            fields: field_desc_empty.as_ptr() as *mut FieldDesc,
            methods: methods.as_obj().cast::<ObjTable>(),
            field_count: 0,
            reserved: [0; 6],
        };
        let receiver = make_struct(&mut vm, &mut type_method, &[]);
        let method_ic = vm.new_closure(method_ic_proto).expect("method ic closure");
        assert_eq!(
            vm.execute(method_ic, &[receiver]).expect("old method call"),
            Value::from_i48(1)
        );
        let new_method = vm.new_native("m", native_value, 2).expect("new method");
        vm_call_table_set(&mut vm, methods, key_m, new_method);
        // Force method table growth as well as value replacement.
        for index in 0..8 {
            let key = vm
                .new_string(format!("m{index}").as_bytes())
                .expect("method key");
            let extra = vm.new_native("n", native_value, 0).expect("extra method");
            vm_call_table_set(&mut vm, methods, key, extra);
        }
        assert_eq!(
            vm.execute(method_ic, &[receiver]).expect("new method call"),
            Value::from_i48(2)
        );
        // SAFETY: The prototype is live while the VM is borrowed in this scope.
        assert_ne!(
            unsafe { *(*method_ic_proto).ic_slots.add(0) },
            0,
            "method cache slot must be populated"
        );
        vm_call_table_set(&mut vm, methods, key_m, Value::NIL);
        let error = vm
            .execute(method_ic, &[receiver])
            .expect_err("deleted method must miss the cache");
        assert!(
            error.message.contains("Unknown method 'm'"),
            "unexpected error: {}",
            error.message
        );
        let restored = vm
            .new_native("m", native_value, 3)
            .expect("restored method");
        vm_call_table_set(&mut vm, methods, key_m, restored);
        assert_eq!(
            vm.execute(method_ic, &[receiver])
                .expect("restored method call"),
            Value::from_i48(3)
        );

        let table_value = vm.new_table(&[]).expect("frozen table");
        let key = vm.new_string(b"x").expect("frozen key");
        vm_call_table_set(&mut vm, table_value, key, Value::from_i48(1));
        // SAFETY: The table value points to a live ObjTable.
        unsafe { (*table_value.as_obj().cast::<ObjTable>()).flags |= TABLE_FLAG_FROZEN };
        let mut noop =
            |_: Value, _: &[Value]| -> Result<Value, elara::value::TableError> { Ok(Value::NIL) };
        let error = table_set(
            table_value,
            key,
            Value::from_i48(2),
            &mut *vm.alloc,
            &mut noop,
        )
        .expect_err("frozen table write");
        assert_eq!(error.message, "Cannot modify frozen table");
    }

    cleanup_vm_objects(&mut alloc, all_objects, &mut pool);
}

fn vm_call_table_set(vm: &mut Vm<'_>, table: Value, key: Value, value: Value) {
    let mut noop =
        |_: Value, _: &[Value]| -> Result<Value, elara::value::TableError> { Ok(Value::NIL) };
    table_set(table, key, value, &mut *vm.alloc, &mut noop).expect("table_set");
}

fn make_struct(vm: &mut Vm<'_>, descriptor: &mut ObjStructType, values: &[Value]) -> Value {
    let Some(ty) = NonNull::new(&raw mut *descriptor) else {
        unreachable!()
    };
    let alloc = &mut *vm.alloc;
    let all_objects = &mut *vm.all_objects;
    let Some(instance) = ObjStruct::new(alloc, all_objects, vm.gc_color, ty) else {
        unreachable!()
    };
    // SAFETY: The instance was just allocated with the descriptor's field_count.
    unsafe {
        let instance_ref = &mut *instance.as_ptr();
        instance_ref.fields_mut()[..values.len()].copy_from_slice(values);
    }
    Value::from_obj(instance.cast::<GcHeader>(), ObjType::Struct)
}
