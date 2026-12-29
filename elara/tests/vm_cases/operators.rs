use core::ptr::{NonNull, null_mut};

use elara::compiler::{
    Instruction, OP_ADD, OP_BAND, OP_CALL, OP_DIV, OP_EQ, OP_GETFIELD, OP_GETTAB, OP_IN, OP_JMP,
    OP_LE, OP_LEN, OP_LOADBOOL, OP_LOADI, OP_LT, OP_MOD, OP_POW, OP_RETURN, OP_SELF, OP_SETFIELD,
    OP_SETTAB, OP_SUB, OP_UNM, ProtoContext,
};
use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{
    FieldDesc, GcHeader, InternPool, ObjEnum, ObjEnumType, ObjString, ObjStruct, ObjStructType,
    ObjTable, ObjType, TypeInfo, Value, VariantDesc, table_freeze, table_get_named,
    table_set_metatable,
};
use elara::vm::{RaisedError, Vm};

use super::support::{build_proto, cleanup_vm_objects, intern, string_constant};

fn native_marked_sum(_vm: &mut Vm<'_>, args: &[Value], data: usize) -> Result<Value, RaisedError> {
    let mut total = data as i64;
    for arg in args {
        if let Some(integer) = arg.to_i64() {
            total = total.wrapping_add(integer);
        }
    }
    Ok(Value::from_i48(total))
}

fn native_value(_vm: &mut Vm<'_>, _args: &[Value], data: usize) -> Result<Value, RaisedError> {
    Ok(Value::from_i48(data as i64))
}

fn native_bool(_vm: &mut Vm<'_>, _args: &[Value], data: usize) -> Result<Value, RaisedError> {
    Ok(Value::from_bool(data != 0))
}

fn native_neg(_vm: &mut Vm<'_>, _args: &[Value], data: usize) -> Result<Value, RaisedError> {
    Ok(Value::from_i48(-(data as i64)))
}

fn string_ptr(value: Value) -> *mut ObjString {
    value.as_obj().cast::<ObjString>()
}

fn binary_proto(
    context: &mut ProtoContext<'_>,
    name: &str,
    opcode: u8,
) -> *mut elara::compiler::ObjProto {
    build_proto(
        name,
        |builder, _| {
            builder.num_params = 2;
            builder.max_stack_size = 4;
            builder.emit(Instruction::make_abc(opcode, 2, 0, 1), 1);
            builder.emit(Instruction::make_abc(OP_RETURN, 2, 1, 0), 1);
        },
        context,
    )
}

fn conditional_proto(
    context: &mut ProtoContext<'_>,
    name: &str,
    opcode: u8,
) -> *mut elara::compiler::ObjProto {
    build_proto(
        name,
        |builder, _| {
            builder.num_params = 2;
            builder.max_stack_size = 4;
            let instructions = [
                Instruction::make_abc(opcode, 0, 0, 1),
                Instruction::make_sj(OP_JMP, 2),
                Instruction::make_abc(OP_LOADBOOL, 2, 1, 0),
                Instruction::make_abc(OP_RETURN, 2, 1, 0),
                Instruction::make_abc(OP_LOADBOOL, 2, 0, 0),
                Instruction::make_abc(OP_RETURN, 2, 1, 0),
            ];
            for instruction in instructions {
                builder.emit(instruction, 1);
            }
        },
        context,
    )
}

fn unary_proto(
    context: &mut ProtoContext<'_>,
    name: &str,
    opcode: u8,
) -> *mut elara::compiler::ObjProto {
    build_proto(
        name,
        |builder, _| {
            builder.num_params = 1;
            builder.max_stack_size = 3;
            builder.emit(Instruction::make_abc(opcode, 1, 0, 0), 1);
            builder.emit(Instruction::make_abc(OP_RETURN, 1, 1, 0), 1);
        },
        context,
    )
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
    // SAFETY: The instance was just allocated with the descriptor's field count.
    unsafe {
        let reference = &mut *instance.as_ptr();
        reference.fields_mut()[..values.len()].copy_from_slice(values);
    }
    Value::from_obj(instance.cast::<GcHeader>(), ObjType::Struct)
}

fn make_enum(vm: &mut Vm<'_>, descriptor: &mut ObjEnumType, variant: u32) -> Value {
    let Some(ty) = NonNull::new(&raw mut *descriptor) else {
        unreachable!()
    };
    let alloc = &mut *vm.alloc;
    let all_objects = &mut *vm.all_objects;
    let Some(instance) = ObjEnum::new(alloc, all_objects, vm.gc_color, ty, variant) else {
        unreachable!()
    };
    Value::from_obj(instance.cast::<GcHeader>(), ObjType::Enum)
}

fn assert_error(result: Result<Value, RaisedError>, message: &str) {
    let error = result.expect_err("expected runtime error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

pub fn vm_struct_enum_field_method_and_type_checking_errors_match_spec() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);

    let (point_name, x_field) = {
        let mut context = ProtoContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        (
            string_ptr(intern(&mut context, b"Point")),
            string_ptr(intern(&mut context, b"x")),
        )
    };
    let (add_key, sub_key, unm_key, len_key, index_key, newindex_key, eq_key, lt_key, le_key) = {
        let mut context = ProtoContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        (
            intern(&mut context, b"__add"),
            intern(&mut context, b"__sub"),
            intern(&mut context, b"__unm"),
            intern(&mut context, b"__len"),
            intern(&mut context, b"__index"),
            intern(&mut context, b"__newindex"),
            intern(&mut context, b"__eq"),
            intern(&mut context, b"__lt"),
            intern(&mut context, b"__le"),
        )
    };

    let (
        add_proto,
        sub_proto,
        div_proto,
        mod_proto,
        pow_proto,
        band_proto,
        unm_proto,
        len_proto,
        gettab_proto,
        settab_proto,
        in_proto,
        eq_proto,
        lt_proto,
        le_proto,
        self_proto,
        field_proto,
        setfield_proto,
        array_push_proto,
        array_join_proto,
        array_unknown_proto,
    ) = {
        let mut context = ProtoContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let gettab_proto = build_proto(
            "gettab",
            |builder, _| {
                builder.num_params = 2;
                builder.max_stack_size = 4;
                builder.emit(Instruction::make_abc(OP_GETTAB, 2, 0, 1), 1);
                builder.emit(Instruction::make_abc(OP_RETURN, 2, 1, 0), 1);
            },
            &mut context,
        );
        let settab_proto = build_proto(
            "settab",
            |builder, _| {
                builder.num_params = 3;
                builder.max_stack_size = 4;
                builder.emit(Instruction::make_abc(OP_SETTAB, 0, 1, 2), 1);
                builder.emit(Instruction::make_abc(OP_RETURN, 2, 1, 0), 1);
            },
            &mut context,
        );
        let in_proto = build_proto(
            "in",
            |builder, _| {
                builder.num_params = 2;
                builder.max_stack_size = 4;
                builder.emit(Instruction::make_abc(OP_IN, 2, 0, 1), 1);
                builder.emit(Instruction::make_abc(OP_RETURN, 2, 1, 0), 1);
            },
            &mut context,
        );
        let self_proto = build_proto(
            "self",
            |builder, context| {
                builder.num_params = 1;
                builder.max_stack_size = 3;
                assert_eq!(string_constant(builder, context, "m"), 0);
                builder.emit(Instruction::make_abc(OP_SELF, 1, 0, 0), 1);
                builder.emit(Instruction::make_abc(OP_RETURN, 1, 1, 0), 1);
            },
            &mut context,
        );
        let field_proto = build_proto(
            "field",
            |builder, context| {
                builder.num_params = 1;
                builder.max_stack_size = 3;
                assert_eq!(string_constant(builder, context, "z"), 0);
                builder.emit(Instruction::make_abc(OP_GETFIELD, 1, 0, 0), 1);
                builder.emit(Instruction::make_abc(OP_RETURN, 1, 1, 0), 1);
            },
            &mut context,
        );
        let setfield_proto = build_proto(
            "setfield",
            |builder, context| {
                builder.num_params = 2;
                builder.max_stack_size = 3;
                assert_eq!(string_constant(builder, context, "x"), 0);
                builder.emit(Instruction::make_abc(OP_SETFIELD, 0, 0, 1), 1);
                builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 1);
            },
            &mut context,
        );
        let array_push_proto = build_proto(
            "array_push",
            |builder, context| {
                builder.num_params = 1;
                builder.max_stack_size = 5;
                assert_eq!(string_constant(builder, context, "push"), 0);
                builder.emit(Instruction::make_abc(OP_SELF, 1, 0, 0), 1);
                builder.emit(Instruction::make_asbx(OP_LOADI, 3, 9), 1);
                builder.emit(Instruction::make_abc(OP_CALL, 1, 3, 1), 1);
                builder.emit(Instruction::make_abc(OP_RETURN, 1, 1, 0), 1);
            },
            &mut context,
        );
        let array_join_proto = build_proto(
            "array_join",
            |builder, context| {
                builder.num_params = 1;
                builder.max_stack_size = 4;
                assert_eq!(string_constant(builder, context, "join"), 0);
                builder.emit(Instruction::make_abc(OP_SELF, 1, 0, 0), 1);
                builder.emit(Instruction::make_abc(OP_CALL, 1, 2, 1), 1);
                builder.emit(Instruction::make_abc(OP_RETURN, 1, 1, 0), 1);
            },
            &mut context,
        );
        let array_unknown_proto = build_proto(
            "array_unknown",
            |builder, context| {
                builder.num_params = 1;
                builder.max_stack_size = 3;
                assert_eq!(string_constant(builder, context, "nope"), 0);
                builder.emit(Instruction::make_abc(OP_SELF, 1, 0, 0), 1);
                builder.emit(Instruction::make_abc(OP_RETURN, 1, 1, 0), 1);
            },
            &mut context,
        );
        (
            binary_proto(&mut context, "add", OP_ADD),
            binary_proto(&mut context, "sub", OP_SUB),
            binary_proto(&mut context, "div", OP_DIV),
            binary_proto(&mut context, "mod", OP_MOD),
            binary_proto(&mut context, "pow", OP_POW),
            binary_proto(&mut context, "band", OP_BAND),
            unary_proto(&mut context, "unm", OP_UNM),
            unary_proto(&mut context, "len", OP_LEN),
            gettab_proto,
            settab_proto,
            in_proto,
            conditional_proto(&mut context, "eq", OP_EQ),
            conditional_proto(&mut context, "lt", OP_LT),
            conditional_proto(&mut context, "le", OP_LE),
            self_proto,
            field_proto,
            setfield_proto,
            array_push_proto,
            array_join_proto,
            array_unknown_proto,
        )
    };

    let mut field_type = TypeInfo {
        tag: 3,
        optional: 0,
        reserved: [0; 6],
    };
    let mut fields = [FieldDesc::new(x_field, &raw mut field_type)];
    let mut struct_type = ObjStructType {
        header: GcHeader::new(ObjType::StructType, 0),
        name: point_name,
        fields: fields.as_mut_ptr(),
        methods: null_mut(),
        field_count: 1,
        reserved: [0; 6],
    };
    let mut variants = [VariantDesc::new(null_mut(), null_mut(), 0)];
    let mut enum_type = ObjEnumType {
        header: GcHeader::new(ObjType::EnumType, 0),
        name: point_name,
        variants: variants.as_mut_ptr(),
        methods: null_mut(),
        variant_count: 1,
        reserved: [0; 6],
    };
    {
        let mut vm = Vm::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let add = vm.new_closure(add_proto).expect("add closure");
        let sub = vm.new_closure(sub_proto).expect("sub closure");
        let div = vm.new_closure(div_proto).expect("div closure");
        let mod_ = vm.new_closure(mod_proto).expect("mod closure");
        let pow = vm.new_closure(pow_proto).expect("pow closure");
        let band = vm.new_closure(band_proto).expect("band closure");
        let unm = vm.new_closure(unm_proto).expect("unm closure");
        let len = vm.new_closure(len_proto).expect("len closure");
        let gettab = vm.new_closure(gettab_proto).expect("gettab closure");
        let settab = vm.new_closure(settab_proto).expect("settab closure");
        let in_op = vm.new_closure(in_proto).expect("in closure");
        let eq = vm.new_closure(eq_proto).expect("eq closure");
        let lt = vm.new_closure(lt_proto).expect("lt closure");
        let le = vm.new_closure(le_proto).expect("le closure");
        let self_op = vm.new_closure(self_proto).expect("self closure");
        let field = vm.new_closure(field_proto).expect("field closure");
        let setfield = vm.new_closure(setfield_proto).expect("setfield closure");
        let array_push = vm
            .new_closure(array_push_proto)
            .expect("array push closure");
        let array_join = vm
            .new_closure(array_join_proto)
            .expect("array join closure");
        let array_unknown = vm
            .new_closure(array_unknown_proto)
            .expect("array unknown closure");

        let max = Value::from_i48((1_i64 << 47) - 1);
        let wrapped = vm
            .execute(add, &[max, Value::from_i48(1)])
            .expect("wrapping add");
        assert_eq!(wrapped.to_i64(), Some(1_i64 << 47));
        let promoted = vm
            .execute(add, &[Value::from_i48(1), Value::from_f64(2.5)])
            .expect("float promotion");
        assert_eq!(promoted, Value::from_f64(3.5));
        let key_s = vm.new_string(b"a").expect("a");
        let key_t = vm.new_string(b"b").expect("b");
        let concat = vm.execute(add, &[key_s, key_t]).expect("string concat");
        assert!(concat.is_obj_type(ObjType::String));
        // SAFETY: The value tag was verified as ObjType::String.
        assert_eq!(
            unsafe { (*concat.as_obj().cast::<ObjString>()).as_bytes() },
            b"ab"
        );
        assert_eq!(
            vm.execute(div, &[Value::from_i48(5), Value::from_i48(2)])
                .expect("float division"),
            Value::from_f64(2.5)
        );
        assert_eq!(
            vm.execute(mod_, &[Value::from_i48(5), Value::from_i48(3)])
                .expect("modulo"),
            Value::from_i48(2)
        );
        assert_eq!(
            vm.execute(pow, &[Value::from_i48(2), Value::from_i48(3)])
                .expect("pow"),
            Value::from_f64(8.0)
        );
        assert_eq!(
            vm.execute(band, &[Value::from_i48(6), Value::from_i48(3)])
                .expect("band"),
            Value::from_i48(2)
        );

        let add_native = vm
            .new_native("__add", native_marked_sum, 100)
            .expect("add native");
        let sub_native = vm
            .new_native("__sub", native_marked_sum, 200)
            .expect("sub native");
        let methods = vm
            .new_table(&[(add_key, add_native), (sub_key, sub_native)])
            .expect("methods");
        struct_type.methods = methods.as_obj().cast::<ObjTable>();
        enum_type.methods = methods.as_obj().cast::<ObjTable>();
        let instance = make_struct(&mut vm, &mut struct_type, &[Value::from_i48(1)]);
        assert_eq!(
            vm.execute(add, &[instance, Value::from_i48(7)])
                .expect("struct __add"),
            Value::from_i48(107)
        );
        assert_eq!(
            vm.execute(sub, &[instance, Value::from_i48(5)])
                .expect("struct __sub"),
            Value::from_i48(205)
        );
        let variant = make_enum(&mut vm, &mut enum_type, 0);
        assert_eq!(
            vm.execute(add, &[variant, Value::from_i48(3)])
                .expect("enum __add"),
            Value::from_i48(103)
        );

        let table_add_native = vm
            .new_native("__add", native_marked_sum, 300)
            .expect("table add");
        let table_unm_native = vm.new_native("__unm", native_neg, 7).expect("table unm");
        let table_len_native = vm.new_native("__len", native_value, 42).expect("table len");
        let table_meta = vm
            .new_table(&[
                (add_key, table_add_native),
                (unm_key, table_unm_native),
                (len_key, table_len_native),
            ])
            .expect("table metatable");
        let table = vm.new_table(&[]).expect("table");
        table_set_metatable(table, table_meta).expect("set metatable");
        assert_eq!(
            vm.execute(add, &[table, Value::from_i48(5)])
                .expect("table __add"),
            Value::from_i48(305)
        );
        assert_eq!(
            vm.execute(unm, &[table]).expect("table __unm"),
            Value::from_i48(-7)
        );
        assert_eq!(
            vm.execute(len, &[table]).expect("table __len"),
            Value::from_i48(42)
        );

        let bad_len_native = vm.new_native("__len", native_bool, 1).expect("bad len");
        let bad_len_meta = vm
            .new_table(&[(len_key, bad_len_native)])
            .expect("bad len meta");
        let bad_len_table = vm.new_table(&[]).expect("bad len table");
        table_set_metatable(bad_len_table, bad_len_meta).expect("bad len metatable");
        assert_error(
            vm.execute(len, &[bad_len_table]),
            "__len must return an int",
        );

        let fallback_key = vm.new_string(b"k").expect("fallback key");
        let fallback = vm
            .new_table(&[(fallback_key, Value::from_i48(9))])
            .expect("fallback table");
        let index_meta = vm
            .new_table(&[(index_key, fallback)])
            .expect("index metatable");
        let indexed = vm.new_table(&[]).expect("indexed table");
        table_set_metatable(indexed, index_meta).expect("index metatable");
        assert_eq!(
            vm.execute(gettab, &[indexed, fallback_key])
                .expect("__index table"),
            Value::from_i48(9)
        );
        let index_fn_native = vm
            .new_native("__index", native_value, 55)
            .expect("index native");
        let index_fn_meta = vm
            .new_table(&[(index_key, index_fn_native)])
            .expect("index fn meta");
        let indexed_fn = vm.new_table(&[]).expect("indexed fn");
        table_set_metatable(indexed_fn, index_fn_meta).expect("index fn meta");
        assert_eq!(
            vm.execute(gettab, &[indexed_fn, fallback_key])
                .expect("__index function"),
            Value::from_i48(55)
        );

        let fallback_write = vm.new_table(&[]).expect("fallback write");
        let newindex_meta = vm
            .new_table(&[(newindex_key, fallback_write)])
            .expect("newindex meta");
        let target = vm.new_table(&[]).expect("target table");
        table_set_metatable(target, newindex_meta).expect("newindex metatable");
        vm.execute(settab, &[target, fallback_key, Value::from_i48(7)])
            .expect("__newindex table");
        assert_eq!(
            table_get_named(fallback_write, "k").expect("fallback lookup"),
            Some(Value::from_i48(7))
        );

        let bad_index_meta = vm
            .new_table(&[(index_key, Value::from_i48(1))])
            .expect("bad index meta");
        let bad_index = vm.new_table(&[]).expect("bad index");
        table_set_metatable(bad_index, bad_index_meta).expect("bad index");
        assert_error(
            vm.execute(gettab, &[bad_index, fallback_key]),
            "__index must be a table or function",
        );
        let bad_newindex_meta = vm
            .new_table(&[(newindex_key, Value::from_i48(1))])
            .expect("bad newindex meta");
        let bad_newindex = vm.new_table(&[]).expect("bad newindex");
        table_set_metatable(bad_newindex, bad_newindex_meta).expect("bad newindex");
        assert_error(
            vm.execute(settab, &[bad_newindex, fallback_key, Value::from_i48(4)]),
            "__newindex must be a table or function",
        );

        let eq_native = vm.new_native("__eq", native_bool, 1).expect("eq native");
        let lt_native = vm.new_native("__lt", native_bool, 1).expect("lt native");
        let le_native = vm.new_native("__le", native_bool, 0).expect("le native");
        let compare_meta = vm
            .new_table(&[
                (eq_key, eq_native),
                (lt_key, lt_native),
                (le_key, le_native),
            ])
            .expect("compare meta");
        let ordered = vm.new_table(&[]).expect("ordered table");
        table_set_metatable(ordered, compare_meta).expect("compare metatable");
        assert_eq!(
            vm.execute(eq, &[ordered, ordered]).expect("__eq"),
            Value::TRUE
        );
        assert_eq!(
            vm.execute(lt, &[ordered, Value::from_i48(1)])
                .expect("__lt"),
            Value::TRUE
        );
        assert_eq!(
            vm.execute(le, &[ordered, Value::from_i48(1)])
                .expect("__le"),
            Value::FALSE
        );

        assert_error(
            vm.execute(add, &[Value::TRUE, Value::from_i48(1)]),
            "Attempt to perform '+' on bool and int",
        );
        assert_error(
            vm.execute(unm, &[key_s]),
            "Attempt to perform '-' on string",
        );
        assert_error(
            vm.execute(len, &[Value::from_i48(1)]),
            "Attempt to get length of int",
        );
        assert_error(
            vm.execute(band, &[Value::from_f64(1.0), Value::from_i48(1)]),
            "Attempt to perform '&' on float and int",
        );
        assert_error(
            vm.execute(mod_, &[Value::from_i48(1), Value::from_i48(0)]),
            "Modulo by zero",
        );
        assert_error(
            vm.execute(lt, &[Value::from_i48(1), key_s]),
            "Attempt to compare int and string",
        );
        assert_error(
            vm.execute(in_op, &[Value::from_i48(1), Value::from_i48(2)]),
            "Attempt to use 'in' with int and int",
        );
        assert_error(
            vm.execute(gettab, &[Value::from_i48(1), key_s]),
            "Attempt to index int",
        );
        assert_error(
            vm.execute(gettab, &[key_s, Value::from_f64(0.0)]),
            "String index must be an int, got float",
        );
        assert_error(
            vm.execute(settab, &[key_s, key_s, Value::from_i48(1)]),
            "Cannot modify string",
        );
        let array = vm.new_array(&[Value::from_i48(1)]).expect("array");
        assert_error(
            vm.execute(settab, &[array, Value::from_i48(5), Value::from_i48(2)]),
            "Array index out of bounds",
        );
        assert_error(
            vm.execute(gettab, &[array, key_s]),
            "Array index must be an int, got string",
        );
        let frozen = vm.new_table(&[]).expect("frozen");
        table_freeze(frozen).expect("freeze");
        assert_error(
            vm.execute(settab, &[frozen, fallback_key, Value::from_i48(1)]),
            "Cannot modify frozen table",
        );
        assert_error(
            vm.execute(field, &[instance]),
            "Unknown field 'z' for type 'Point'",
        );
        assert_error(
            vm.execute(self_op, &[instance]),
            "Unknown method 'm' on type 'Point'",
        );
        assert_eq!(
            vm.execute(setfield, &[instance, Value::from_i48(5)])
                .expect("typed field write"),
            instance
        );
        assert_error(
            vm.execute(setfield, &[instance, key_s]),
            "Type mismatch: expected int, got string",
        );

        let method_array = vm.new_array(&[Value::from_i48(1)]).expect("method array");
        assert_eq!(
            vm.execute(array_push, &[method_array])
                .expect("array push method"),
            Value::from_i48(2)
        );
        let joined = vm
            .execute(array_join, &[method_array])
            .expect("array join method");
        // SAFETY: The value tag was verified as ObjType::String.
        assert_eq!(
            unsafe { (*joined.as_obj().cast::<ObjString>()).as_bytes() },
            b"19"
        );
        assert_error(
            vm.execute(array_unknown, &[method_array]),
            "Attempt to call method 'nope' on array",
        );
    }

    cleanup_vm_objects(&mut alloc, all_objects, &mut pool);
}
