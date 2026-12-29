use core::ptr::{NonNull, null_mut};

use elara::compiler::{
    Instruction, OP_ADD, OP_ARRAYSPREAD, OP_CHECKTYPE, OP_FORIN, OP_FORLOOP, OP_FORPREP,
    OP_GETFIELD, OP_GETI, OP_GETTAG, OP_IMPORT, OP_ISTYPE, OP_JMP, OP_LEN, OP_LOADI, OP_MOVE,
    OP_NEWARRAY, OP_NEWENUM, OP_NEWSTRUCT, OP_NEWTUPLE, OP_RETURN, OP_SETFIELD, OP_SETLIST,
    ProtoContext,
};
use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::types::{ObjTypeInfo, TypeRef};
use elara::value::{
    FieldDesc, GcHeader, InternPool, ObjEnumType, ObjStruct, ObjStructType, ObjTuple, ObjType,
    Value, VariantDesc,
};
use elara::vm::{ModuleCache, ModuleError, Vm};

use super::support::{build_proto, cleanup_vm_objects, intern, span, string_constant};

fn tuple_values(value: Value) -> Vec<Value> {
    assert!(value.is_obj_type(ObjType::Tuple), "expected tuple");
    // SAFETY: The value tag was verified as ObjType::Tuple.
    unsafe { (*value.as_obj().cast::<ObjTuple>()).values().to_vec() }
}

fn string_ptr(value: Value) -> *mut elara::value::ObjString {
    value.as_obj().cast::<elara::value::ObjString>()
}

pub fn istype_checktype_gettag_and_struct_enum_constructors_execute() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);

    let (point_name, x_name, shape_name, circle_name, radius_name, empty_name) = {
        let mut context = ProtoContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        (
            string_ptr(intern(&mut context, b"Point")),
            string_ptr(intern(&mut context, b"x")),
            string_ptr(intern(&mut context, b"Shape")),
            string_ptr(intern(&mut context, b"Circle")),
            string_ptr(intern(&mut context, b"radius")),
            string_ptr(intern(&mut context, b"Empty")),
        )
    };
    let mut struct_fields = [FieldDesc::new(x_name, null_mut())];
    let mut struct_type = ObjStructType {
        header: GcHeader::new(ObjType::StructType, 0),
        name: point_name,
        fields: struct_fields.as_mut_ptr(),
        methods: null_mut(),
        field_count: 1,
        reserved: [0; 6],
    };
    let mut circle_fields = [FieldDesc::new(radius_name, null_mut())];
    let mut enum_variants = [
        VariantDesc::new(circle_name, circle_fields.as_mut_ptr(), 1),
        VariantDesc::new(empty_name, null_mut(), 0),
    ];
    let mut enum_type = ObjEnumType {
        header: GcHeader::new(ObjType::EnumType, 0),
        name: shape_name,
        variants: enum_variants.as_mut_ptr(),
        methods: null_mut(),
        variant_count: 2,
        reserved: [0; 6],
    };
    let struct_type_value = Value::from_obj(
        NonNull::new(&raw mut struct_type.header).expect("non-null"),
        ObjType::StructType,
    );
    let enum_type_value = Value::from_obj(
        NonNull::new(&raw mut enum_type.header).expect("non-null"),
        ObjType::EnumType,
    );
    let type_ref = TypeRef::struct_ref(&raw mut struct_type);
    let type_info = ObjTypeInfo::from_type_ref(&mut alloc, &mut all_objects, 0, &type_ref)
        .expect("struct type info");
    let type_info_value = Value::from_obj(type_info.cast::<GcHeader>(), ObjType::TypeInfo);

    let (
        new_struct_proto,
        new_enum_proto,
        gettag_proto,
        istype_proto,
        checktype_proto,
        new_tuple_proto,
        spread_proto,
        range_proto,
        forin_proto,
        import_proto,
    ) = {
        let mut context = ProtoContext::new(&mut alloc, &mut all_objects, &mut pool, 0);

        let new_struct_proto = build_proto(
            "new_struct",
            |builder, context| {
                builder.max_stack_size = 4;
                assert_eq!(
                    builder
                        .add_constant(struct_type_value, span())
                        .expect("type const"),
                    0
                );
                assert_eq!(string_constant(builder, context, "x"), 1);
                let instructions = [
                    Instruction::make_abx(OP_NEWSTRUCT, 0, 0),
                    Instruction::make_asbx(OP_LOADI, 1, 42),
                    Instruction::make_abc(OP_SETFIELD, 0, 1, 1),
                    Instruction::make_abc(OP_RETURN, 0, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let new_enum_proto = build_proto(
            "new_enum",
            |builder, _| {
                builder.max_stack_size = 3;
                assert_eq!(
                    builder
                        .add_constant(enum_type_value, span())
                        .expect("enum const"),
                    0
                );
                let instructions = [
                    Instruction::make_abc(OP_NEWENUM, 0, 0, 1),
                    Instruction::make_abc(OP_RETURN, 0, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let gettag_proto = build_proto(
            "gettag",
            |builder, _| {
                builder.num_params = 1;
                builder.max_stack_size = 2;
                builder.emit(Instruction::make_abc(OP_GETTAG, 1, 0, 0), 1);
                builder.emit(Instruction::make_abc(OP_RETURN, 1, 1, 0), 1);
            },
            &mut context,
        );

        let istype_proto = build_proto(
            "istype",
            |builder, _| {
                builder.num_params = 1;
                builder.max_stack_size = 2;
                assert_eq!(
                    builder
                        .add_constant(type_info_value, span())
                        .expect("type info const"),
                    0
                );
                builder.emit(Instruction::make_abx(OP_ISTYPE, 0, 0), 1);
                builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 1);
            },
            &mut context,
        );

        let checktype_proto = build_proto(
            "checktype",
            |builder, _| {
                builder.num_params = 1;
                builder.max_stack_size = 2;
                assert_eq!(
                    builder
                        .add_constant(type_info_value, span())
                        .expect("type info const"),
                    0
                );
                builder.emit(Instruction::make_abx(OP_CHECKTYPE, 0, 0), 1);
                builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 1);
            },
            &mut context,
        );

        let new_tuple_proto = build_proto(
            "new_tuple",
            |builder, _| {
                builder.max_stack_size = 3;
                let instructions = [
                    Instruction::make_asbx(OP_LOADI, 0, 7),
                    Instruction::make_asbx(OP_LOADI, 1, 8),
                    Instruction::make_abc(OP_NEWTUPLE, 2, 0, 2),
                    Instruction::make_abc(OP_RETURN, 2, 1, 0),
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
                builder.max_stack_size = 8;
                let instructions = [
                    Instruction::make_abc(OP_NEWARRAY, 0, 0, 0),
                    Instruction::make_abc(OP_NEWARRAY, 1, 0, 0),
                    Instruction::make_asbx(OP_LOADI, 2, 4),
                    Instruction::make_asbx(OP_LOADI, 3, 5),
                    Instruction::make_abc(OP_SETLIST, 1, 2, 2),
                    Instruction::make_abc(OP_ARRAYSPREAD, 0, 1, 0),
                    Instruction::make_abc(OP_LEN, 4, 0, 0),
                    Instruction::make_abc(OP_GETI, 5, 0, 1),
                    Instruction::make_abc(OP_NEWTUPLE, 6, 4, 2),
                    Instruction::make_abc(OP_RETURN, 6, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let range_proto = build_proto(
            "range",
            |builder, _| {
                builder.max_stack_size = 6;
                let instructions = [
                    Instruction::make_asbx(OP_LOADI, 0, 0),
                    Instruction::make_asbx(OP_LOADI, 1, 3),
                    Instruction::make_asbx(OP_LOADI, 2, 1),
                    Instruction::make_asbx(OP_LOADI, 3, 0),
                    Instruction::make_asbx(OP_LOADI, 4, 0),
                    Instruction::make_asbx(OP_FORPREP, 0, 2),
                    Instruction::make_abc(OP_ADD, 4, 4, 0),
                    Instruction::make_asbx(OP_FORLOOP, 0, -2),
                    Instruction::make_abc(OP_RETURN, 4, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let forin_proto = build_proto(
            "forin",
            |builder, _| {
                builder.num_params = 1;
                builder.max_stack_size = 7;
                let instructions = [
                    Instruction::make_abc(OP_MOVE, 2, 0, 0),
                    Instruction::make_asbx(OP_LOADI, 1, 0),
                    Instruction::make_asbx(OP_LOADI, 5, 0),
                    Instruction::make_asbx(OP_FORIN, 1, 2),
                    Instruction::make_abc(OP_ADD, 5, 5, 4),
                    Instruction::make_sj(OP_JMP, -3),
                    Instruction::make_abc(OP_RETURN, 5, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let import_proto = build_proto(
            "import",
            |builder, context| {
                builder.max_stack_size = 3;
                assert_eq!(string_constant(builder, context, "demo"), 0);
                assert_eq!(string_constant(builder, context, "x"), 1);
                let instructions = [
                    Instruction::make_abx(OP_IMPORT, 0, 0),
                    Instruction::make_abc(OP_GETFIELD, 1, 0, 1),
                    Instruction::make_abc(OP_RETURN, 1, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        (
            new_struct_proto,
            new_enum_proto,
            gettag_proto,
            istype_proto,
            checktype_proto,
            new_tuple_proto,
            spread_proto,
            range_proto,
            forin_proto,
            import_proto,
        )
    };

    {
        let mut vm = Vm::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let new_struct = vm
            .new_closure(new_struct_proto)
            .expect("new_struct closure");
        let instance = vm.execute(new_struct, &[]).expect("NEWSTRUCT/SETFIELD");
        assert!(instance.is_obj_type(ObjType::Struct));
        // SAFETY: The value tag was verified as ObjType::Struct.
        let fields = unsafe { (*instance.as_obj().cast::<ObjStruct>()).fields().to_vec() };
        assert_eq!(fields, vec![Value::from_i48(42)]);

        let new_enum = vm.new_closure(new_enum_proto).expect("new_enum closure");
        let enum_value = vm.execute(new_enum, &[]).expect("NEWENUM");
        assert!(enum_value.is_obj_type(ObjType::Enum));
        // SAFETY: The value tag was verified as ObjType::Enum.
        assert_eq!(
            unsafe { (*enum_value.as_obj().cast::<elara::value::ObjEnum>()).variant },
            1
        );

        let gettag = vm.new_closure(gettag_proto).expect("gettag closure");
        assert_eq!(
            vm.execute(gettag, &[enum_value]).expect("GETTAG enum"),
            Value::from_i48(1)
        );
        assert_eq!(
            vm.execute(gettag, &[Value::from_i48(5)])
                .expect("GETTAG non-enum"),
            Value::from_i48(-1)
        );

        let istype = vm.new_closure(istype_proto).expect("istype closure");
        assert_eq!(
            vm.execute(istype, &[instance]).expect("ISTYPE match"),
            Value::TRUE
        );
        assert_eq!(
            vm.execute(istype, &[Value::from_i48(3)])
                .expect("ISTYPE miss"),
            Value::FALSE
        );

        let checktype = vm.new_closure(checktype_proto).expect("checktype closure");
        assert_eq!(
            vm.execute(checktype, &[instance]).expect("CHECKTYPE match"),
            instance
        );
        let error = vm
            .execute(checktype, &[Value::from_i48(3)])
            .expect_err("CHECKTYPE mismatch");
        assert_eq!(error.status, ElaraStatus::ErrRuntime);
        assert_eq!(error.message, "Type mismatch: expected Point, got int");

        let new_tuple = vm.new_closure(new_tuple_proto).expect("new_tuple closure");
        assert_eq!(
            tuple_values(vm.execute(new_tuple, &[]).expect("NEWTUPLE")),
            vec![Value::from_i48(7), Value::from_i48(8)]
        );

        let spread = vm.new_closure(spread_proto).expect("spread closure");
        assert_eq!(
            tuple_values(vm.execute(spread, &[]).expect("ARRAYSPREAD")),
            vec![Value::from_i48(2), Value::from_i48(5)]
        );

        let range = vm.new_closure(range_proto).expect("range closure");
        assert_eq!(
            vm.execute(range, &[]).expect("FORPREP/FORLOOP"),
            Value::from_i48(3)
        );

        let forin = vm.new_closure(forin_proto).expect("forin closure");
        let array = vm
            .new_array(&[Value::from_i48(1), Value::from_i48(2), Value::from_i48(3)])
            .expect("iterable array");
        assert_eq!(
            vm.execute(forin, &[array]).expect("FORIN"),
            Value::from_i48(6)
        );

        let exports_key = vm.new_string(b"x").expect("export key");
        let exports = vm
            .new_table(&[(exports_key, Value::from_i48(42))])
            .expect("exports table");
        vm.set_module_loader(Box::new(move |key: &str, _: &mut ModuleCache| {
            if key == "demo" {
                Ok(exports)
            } else {
                Err(ModuleError::not_found(key))
            }
        }));
        let import = vm.new_closure(import_proto).expect("import closure");
        assert_eq!(
            vm.execute(import, &[]).expect("OP_IMPORT"),
            Value::from_i48(42)
        );
    }

    cleanup_vm_objects(&mut alloc, all_objects, &mut pool);
}
