use core::mem::size_of;
use core::ptr::null_mut;

use elara::ast::Span;
use elara::compiler::{
    ConstValue, ELARA_MAX_CONSTANTS, Instruction, LineRun, ObjProto, PROTO_FLAG_METHOD,
    PROTO_FLAG_MODULE, ProtoBuilder, ProtoContext, UpvalDesc,
};
use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{
    FieldDesc, GcHeader, InternPool, ObjBoxedI64, ObjEnumType, ObjString, ObjStructType, ObjType,
    Value, VariantDesc,
};

fn string_bytes(pointer: *mut ObjString) -> Vec<u8> {
    assert!(!pointer.is_null());
    // SAFETY: The prototype stores live ObjString names allocated by the pool.
    unsafe { (*pointer).as_bytes().to_vec() }
}

pub(super) fn cleanup_proto_objects(
    alloc: &mut GcAllocator,
    all_objects: *mut GcHeader,
    pool: &mut InternPool,
) {
    // SAFETY: Every remaining object on `all_objects` was allocated by this
    // test's proto builders and interning pool; buffers are freed first.
    unsafe {
        let mut current = all_objects;
        while !current.is_null() {
            let next = (*current).next;
            match (*current).obj_type {
                ObjType::Proto => {
                    let proto = current.cast::<ObjProto>();
                    if !(*proto).code.is_null() {
                        alloc.free_bytes(
                            (*proto).code.cast::<u8>(),
                            (*proto).code_capacity as usize * size_of::<Instruction>(),
                        );
                    }
                    if !(*proto).ic_slots.is_null() {
                        alloc.free_bytes(
                            (*proto).ic_slots.cast::<u8>(),
                            (*proto).code_capacity as usize * size_of::<u32>(),
                        );
                    }
                    if !(*proto).constants.is_null() {
                        alloc.free_bytes(
                            (*proto).constants.cast::<u8>(),
                            (*proto).const_capacity as usize * size_of::<Value>(),
                        );
                    }
                    if !(*proto).protos.is_null() {
                        alloc.free_bytes(
                            (*proto).protos.cast::<u8>(),
                            (*proto).proto_capacity as usize * size_of::<*mut ObjProto>(),
                        );
                    }
                    if !(*proto).upvalues.is_null() {
                        alloc.free_bytes(
                            (*proto).upvalues.cast::<u8>(),
                            (*proto).upvalue_count as usize * size_of::<UpvalDesc>(),
                        );
                    }
                    if !(*proto).line_runs.is_null() {
                        alloc.free_bytes(
                            (*proto).line_runs.cast::<u8>(),
                            (*proto).line_run_capacity as usize * size_of::<LineRun>(),
                        );
                    }
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjProto>());
                }
                ObjType::String => {
                    let string = current.cast::<ObjString>();
                    let bytes = ObjString::alloc_size((*string).byte_len as usize);
                    alloc.free_bytes(current.cast::<u8>(), bytes);
                }
                ObjType::BoxedI64 => {
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjBoxedI64>());
                }
                ObjType::StructType => {
                    let descriptor = current.cast::<ObjStructType>();
                    if !(*descriptor).fields.is_null() {
                        alloc.free_bytes(
                            (*descriptor).fields.cast::<u8>(),
                            (*descriptor).field_count as usize * size_of::<FieldDesc>(),
                        );
                    }
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjStructType>());
                }
                ObjType::EnumType => {
                    let descriptor = current.cast::<ObjEnumType>();
                    if !(*descriptor).variants.is_null() {
                        for index in 0..(*descriptor).variant_count as usize {
                            let variant = (*descriptor).variants.add(index);
                            if !(*variant).fields.is_null() {
                                alloc.free_bytes(
                                    (*variant).fields.cast::<u8>(),
                                    (*variant).field_count as usize * size_of::<FieldDesc>(),
                                );
                            }
                        }
                        alloc.free_bytes(
                            (*descriptor).variants.cast::<u8>(),
                            (*descriptor).variant_count as usize * size_of::<VariantDesc>(),
                        );
                    }
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjEnumType>());
                }
                _ => {}
            }
            current = next;
        }
    }
    pool.clear_buckets(alloc);
    assert_eq!(alloc.bytes_allocated, 0);
}

pub fn compiler_folds_constants_and_selects_immediates_rk_and_fused_branches() {
    let span = Span {
        start: 0,
        end: 0,
        line: 1,
        column: 1,
    };
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let mut context = ProtoContext::new(&mut alloc, &mut all_objects, &mut pool, 0);

    let mut child_builder = ProtoBuilder::new("child");
    child_builder.source_name = "test.ela".to_string();
    child_builder.flags = PROTO_FLAG_METHOD;
    child_builder.num_params = 1;
    child_builder.is_vararg = true;
    child_builder.max_stack_size = 3;
    assert_eq!(child_builder.emit(Instruction(0x101), 10), 0);
    assert_eq!(child_builder.emit(Instruction(0x202), 10), 1);
    assert_eq!(child_builder.emit(Instruction(0x303), 11), 2);
    assert_eq!(
        child_builder.line_runs,
        [
            LineRun { line: 10, count: 2 },
            LineRun { line: 11, count: 1 },
        ]
    );
    let child = child_builder.build(&mut context).expect("child build");
    // SAFETY: `child` is a live ObjProto allocated by the builder.
    unsafe {
        assert_eq!((*child).header.obj_type, ObjType::Proto);
        assert_eq!((*child).flags, PROTO_FLAG_METHOD);
        assert_eq!((*child).num_params, 1);
        assert_eq!((*child).is_vararg, 1);
        assert_eq!((*child).max_stack_size, 3);
        assert_eq!((*child).code_count, 3);
        assert_eq!((*child).code_capacity, 3);
        assert_eq!(
            core::slice::from_raw_parts((*child).code, 3),
            [Instruction(0x101), Instruction(0x202), Instruction(0x303),]
        );
        assert_eq!(core::slice::from_raw_parts((*child).ic_slots, 3), [0, 0, 0]);
        assert_eq!((*child).line_run_count, 2);
        assert_eq!(
            core::slice::from_raw_parts((*child).line_runs, 2),
            [
                LineRun { line: 10, count: 2 },
                LineRun { line: 11, count: 1 },
            ]
        );
        assert_eq!((*child).get_line(0), 10);
        assert_eq!((*child).get_line(1), 10);
        assert_eq!((*child).get_line(2), 11);
        assert_eq!((*child).get_line(3), 0);
        assert_eq!(string_bytes((*child).name), b"child");
        assert_eq!(string_bytes((*child).source_name), b"test.ela");
        assert_eq!((*child).const_count, 0);
        assert_eq!((*child).proto_count, 0);
        assert_eq!((*child).upvalue_count, 0);
    }

    let mut parent_builder = ProtoBuilder::new("main");
    parent_builder.source_name = "test.ela".to_string();
    parent_builder.flags = PROTO_FLAG_MODULE;
    parent_builder.max_stack_size = 4;
    for (instruction, line) in [
        (Instruction(1), 1),
        (Instruction(2), 1),
        (Instruction(3), 2),
        (Instruction(4), 2),
        (Instruction(5), 2),
    ] {
        parent_builder.emit(instruction, line);
    }

    assert_eq!(
        parent_builder
            .add_constant(Value::from_i48(7), span)
            .expect("constant 7"),
        0
    );
    assert_eq!(
        parent_builder
            .add_constant(Value::from_i48(7), span)
            .expect("dedup constant 7"),
        0
    );
    assert_eq!(
        parent_builder
            .add_constant(Value::from_i48(8), span)
            .expect("constant 8"),
        1
    );
    assert_eq!(
        parent_builder
            .add_constant_value(&mut context, ConstValue::String("hello".to_string()), span)
            .expect("string constant"),
        2
    );
    assert_eq!(
        parent_builder
            .add_constant_value(&mut context, ConstValue::String("hello".to_string()), span)
            .expect("dedup string constant"),
        2
    );
    assert_eq!(
        parent_builder
            .add_constant_value(&mut context, ConstValue::String("world".to_string()), span)
            .expect("second string"),
        3
    );
    let boxed_value = 1_i64 << 50;
    assert_eq!(
        parent_builder
            .add_constant_value(&mut context, ConstValue::Int(boxed_value), span)
            .expect("boxed constant"),
        4
    );
    assert_eq!(
        parent_builder
            .add_constant_value(&mut context, ConstValue::Int(boxed_value), span)
            .expect("dedup boxed constant"),
        4
    );
    assert_eq!(
        parent_builder
            .constants
            .iter()
            .filter(|value| value.to_i64() == Some(boxed_value))
            .count(),
        1
    );

    let upvalue_one = UpvalDesc {
        index: 1,
        is_local: 1,
        is_const: 0,
        reserved: 0,
    };
    let upvalue_two = UpvalDesc {
        index: 2,
        is_local: 0,
        is_const: 1,
        reserved: 0,
    };
    assert_eq!(
        parent_builder
            .add_upvalue(upvalue_one, span)
            .expect("upvalue one"),
        0
    );
    assert_eq!(
        parent_builder
            .add_upvalue(upvalue_one, span)
            .expect("dedup upvalue"),
        0
    );
    assert_eq!(
        parent_builder
            .add_upvalue(upvalue_two, span)
            .expect("upvalue two"),
        1
    );
    assert_eq!(
        parent_builder
            .add_child_proto(child, span)
            .expect("child proto"),
        0
    );

    let parent = parent_builder.build(&mut context).expect("parent build");
    // SAFETY: `parent` is a live ObjProto allocated by the builder.
    unsafe {
        assert_eq!((*parent).header.obj_type, ObjType::Proto);
        assert_eq!((*parent).flags, PROTO_FLAG_MODULE);
        assert_eq!((*parent).max_stack_size, 4);
        assert_eq!((*parent).code_count, 5);
        assert_eq!((*parent).line_run_count, 2);
        assert_eq!(
            core::slice::from_raw_parts((*parent).line_runs, 2),
            [LineRun { line: 1, count: 2 }, LineRun { line: 2, count: 3 },]
        );
        assert_eq!((*parent).get_line(0), 1);
        assert_eq!((*parent).get_line(2), 2);
        assert_eq!((*parent).get_line(4), 2);
        assert_eq!((*parent).const_count, 5);
        assert_eq!((*parent).const_capacity, 5);
        let constants = core::slice::from_raw_parts((*parent).constants, 5);
        assert_eq!(constants[0], Value::from_i48(7));
        assert_eq!(constants[1], Value::from_i48(8));
        assert_eq!(
            string_bytes(constants[2].as_obj().cast::<ObjString>()),
            b"hello"
        );
        assert_eq!(
            string_bytes(constants[3].as_obj().cast::<ObjString>()),
            b"world"
        );
        assert_eq!(constants[4].to_i64(), Some(boxed_value));
        assert_eq!(constants[4].obj_type(), Some(ObjType::BoxedI64));
        assert_eq!((*parent).proto_count, 1);
        assert_eq!(*(*parent).protos, child);
        assert_eq!((*parent).upvalue_count, 2);
        assert_eq!(
            core::slice::from_raw_parts((*parent).upvalues, 2),
            [upvalue_one, upvalue_two]
        );
        assert_eq!(string_bytes((*parent).name), b"main");
        assert_eq!(string_bytes((*parent).source_name), b"test.ela");
    }

    let mut upvalues = ProtoBuilder::new("u");
    for index in 0..255u16 {
        let descriptor = UpvalDesc {
            index: index as u8,
            is_local: 1,
            is_const: 0,
            reserved: 0,
        };
        assert_eq!(
            upvalues
                .add_upvalue(descriptor, span)
                .expect("upvalue within limit"),
            index as u8
        );
    }
    let upvalue_error = upvalues
        .add_upvalue(
            UpvalDesc {
                index: 255,
                is_local: 0,
                is_const: 0,
                reserved: 0,
            },
            span,
        )
        .expect_err("upvalue limit");
    assert_eq!(upvalue_error.status, ElaraStatus::ErrSyntax);
    assert_eq!(upvalue_error.message, "Too many upvalues (max 255)");

    let mut constants = ProtoBuilder::new("c");
    for value in 0..ELARA_MAX_CONSTANTS {
        assert_eq!(
            constants
                .add_constant(Value::from_i48(value as i64), span)
                .expect("constant within limit"),
            value as u16
        );
    }
    let constant_error = constants
        .add_constant(Value::from_i48(999_999), span)
        .expect_err("constant limit");
    assert_eq!(constant_error.status, ElaraStatus::ErrSyntax);
    assert_eq!(constant_error.message, "Constant pool overflow (max 65535)");

    super::exprdesc::check_exprdesc_folding_and_jumps();

    cleanup_proto_objects(&mut alloc, all_objects, &mut pool);
}
