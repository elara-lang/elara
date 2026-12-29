use core::ptr::null_mut;

use elara::ast::{Span, TypeExpr, TypeExprKind};
use elara::compiler::bytecode::{
    BYTECODE_MAGIC, BuiltinTypeTag, BytecodeConstant, BytecodeExport, BytecodeExportKind,
    BytecodeField, BytecodeHeader, BytecodeInterface, BytecodeLineRun, BytecodeProto,
    BytecodeReader, BytecodeType, BytecodeTypeTable, BytecodeUpvalue, BytecodeVariant,
    CANONICAL_NAN_BITS, ENDIANNESS_LITTLE, FLAG_STRIP_DEBUG_INFO, HEADER_SIZE, PTR_SIZE_COMPAT,
    VERSION_MAJOR, VERSION_MINOR, crc32c, encode_container, encode_module_payload,
    encode_module_tables, encode_stripped_container, read_f64_le, read_i64_le, read_u16_le,
    read_u32_le, write_f64_le, write_i64_le, write_u16_le, write_u32_le,
};
use elara::compiler::{
    Instruction, ModuleInterface, ModuleValueKind, OP_LOADI, OP_RETURN, OP_SETFIELD,
};
use elara::gc::GcAllocator;
use elara::stdlib::{GcContext, GcModule};
use elara::types::{
    EnumTypeDecl, FieldInfo, ObjTypeInfo, StructTypeDecl, TypeDeclInfo, TypeDeclKind, TypeTag,
    VariantInfo,
};
use elara::value::{GcHeader, InternPool, ObjString, ObjType, Value};
use elara::vm::{ObjClosure, load_bytecode};

#[test]
fn bytecode_round_trips_types_interfaces_protos_constants_upvalues_and_line_tables() {
    assert_eq!(crc32c(b"123456789"), 0xE306_9283);

    let mut le = Vec::new();
    write_u16_le(&mut le, 0x1234);
    write_u32_le(&mut le, 0x89AB_CDEF);
    write_i64_le(&mut le, -0x0123_4567_89AB_CDEF);
    write_f64_le(&mut le, 3.5);
    assert_eq!(read_u16_le(&le, 0), Some(0x1234));
    assert_eq!(read_u32_le(&le, 2), Some(0x89AB_CDEF));
    assert_eq!(read_i64_le(&le, 6), Some(-0x0123_4567_89AB_CDEF));
    assert_eq!(read_f64_le(&le, 14), Some(3.5));
    assert_eq!(read_u32_le(&le, le.len()), None);

    let payload = b"section-payload";
    let header = BytecodeHeader::new(payload, 0);
    assert_eq!(header.version_major, VERSION_MAJOR);
    assert_eq!(header.version_minor, VERSION_MINOR);
    assert_eq!(header.endianness, ENDIANNESS_LITTLE);
    assert_eq!(header.ptr_size_compat, PTR_SIZE_COMPAT);
    assert_eq!(header.payload_len, payload.len() as u32);
    assert_eq!(header.payload_crc32c, crc32c(payload));
    assert!(!header.is_stripped());

    let encoded = header.encode();
    assert_eq!(encoded.len(), HEADER_SIZE);
    assert_eq!(&encoded[0..8], &BYTECODE_MAGIC);
    assert_eq!(encoded[0x08], 1);
    assert_eq!(encoded[0x09], 0);
    assert_eq!(encoded[0x0A], 1);
    assert_eq!(encoded[0x0B], 8);
    assert_eq!(read_u16_le(&encoded, 0x0C), Some(0));
    assert_eq!(read_u32_le(&encoded, 0x0E), Some(payload.len() as u32));
    assert_eq!(read_u32_le(&encoded, 0x12), Some(crc32c(payload)));
    assert!(encoded[0x16..0x20].iter().all(|byte| *byte == 0));
    assert_eq!(BytecodeHeader::decode(&encoded), Some(header));

    let container = encode_container(payload, 0);
    assert_eq!(&container[..HEADER_SIZE], &encoded);
    assert_eq!(&container[HEADER_SIZE..], payload);

    let stripped = BytecodeHeader::stripped(payload);
    assert!(stripped.is_stripped());
    assert_eq!(stripped.flags, FLAG_STRIP_DEBUG_INFO);
    let stripped_container = encode_stripped_container(payload);
    assert_eq!(&stripped_container[..HEADER_SIZE], &stripped.encode());
    assert_eq!(&stripped_container[HEADER_SIZE..], payload);
    assert_eq!(
        BytecodeHeader::decode(&stripped_container[..HEADER_SIZE]),
        Some(stripped)
    );
    assert!(BytecodeHeader::decode(&encoded[..HEADER_SIZE - 1]).is_none());

    let direct = BytecodeTypeTable {
        types: vec![
            BytecodeType::Builtin(BuiltinTypeTag::Bool),
            BytecodeType::Optional(0),
            BytecodeType::Tuple(vec![0, 1]),
            BytecodeType::Struct {
                name: "S".to_string(),
                fields: vec![BytecodeField {
                    name: "x".to_string(),
                    type_index: 0,
                }],
            },
            BytecodeType::Enum {
                name: "E".to_string(),
                variants: vec![
                    BytecodeVariant {
                        name: "A".to_string(),
                        fields: Vec::new(),
                    },
                    BytecodeVariant {
                        name: "B".to_string(),
                        fields: vec![BytecodeField {
                            name: "value".to_string(),
                            type_index: 0,
                        }],
                    },
                ],
            },
        ],
    };
    let mut direct_bytes = Vec::new();
    direct.encode(&mut direct_bytes).expect("encode type table");
    let mut direct_reader = BytecodeReader::new(&direct_bytes);
    assert_eq!(
        BytecodeTypeTable::decode(&mut direct_reader).expect("decode type table"),
        direct
    );
    assert!(direct_reader.is_empty());
    assert!(BytecodeTypeTable::decode(&mut BytecodeReader::new(&direct_bytes[..3])).is_err());

    let span = Span {
        start: 0,
        end: 0,
        line: 1,
        column: 1,
    };
    let int_type = TypeExpr {
        kind: TypeExprKind::Named("int".to_string()),
        span,
    };
    let point = TypeDeclInfo {
        name: "Point".to_string(),
        kind: TypeDeclKind::Struct(StructTypeDecl {
            name: "Point".to_string(),
            fields: vec![FieldInfo {
                name: "x".to_string(),
                ty: int_type.clone(),
                span,
            }],
            span,
        }),
        span,
    };
    let shape = TypeDeclInfo {
        name: "Shape".to_string(),
        kind: TypeDeclKind::Enum(EnumTypeDecl {
            name: "Shape".to_string(),
            variants: vec![
                VariantInfo {
                    name: "Circle".to_string(),
                    fields: Vec::new(),
                    span,
                },
                VariantInfo {
                    name: "Rect".to_string(),
                    fields: vec![
                        FieldInfo {
                            name: "w".to_string(),
                            ty: int_type.clone(),
                            span,
                        },
                        FieldInfo {
                            name: "h".to_string(),
                            ty: int_type,
                            span,
                        },
                    ],
                    span,
                },
            ],
            span,
        }),
        span,
    };
    let mut interface = ModuleInterface::default();
    interface
        .values
        .insert("run".to_string(), ModuleValueKind::Function);
    interface.exported_types.insert("Point".to_string());
    interface.exported_types.insert("Shape".to_string());
    interface.types.insert("Point".to_string(), point);
    interface.types.insert("Shape".to_string(), shape);
    let (module_types, module_exports) =
        encode_module_tables(&interface).expect("encode module tables");
    assert_eq!(
        module_exports.exports,
        vec![
            BytecodeExport {
                name: "run".to_string(),
                kind: BytecodeExportKind::Value,
            },
            BytecodeExport {
                name: "Point".to_string(),
                kind: BytecodeExportKind::Type(1),
            },
            BytecodeExport {
                name: "Shape".to_string(),
                kind: BytecodeExportKind::Type(2),
            },
        ]
    );
    let mut module_payload = Vec::new();
    module_types
        .encode(&mut module_payload)
        .expect("encode module types");
    module_exports
        .encode(&mut module_payload)
        .expect("encode module exports");
    let mut module_reader = BytecodeReader::new(&module_payload);
    assert_eq!(
        BytecodeTypeTable::decode(&mut module_reader).expect("decode module types"),
        module_types
    );
    assert_eq!(
        BytecodeInterface::decode(&mut module_reader).expect("decode module exports"),
        module_exports
    );
    assert!(module_reader.is_empty());

    let too_long = BytecodeTypeTable {
        types: vec![BytecodeType::Struct {
            name: "a".repeat(256),
            fields: Vec::new(),
        }],
    };
    assert!(too_long.encode(&mut Vec::new()).is_err());
    let duplicate = BytecodeInterface {
        exports: vec![
            BytecodeExport {
                name: "x".to_string(),
                kind: BytecodeExportKind::Value,
            },
            BytecodeExport {
                name: "x".to_string(),
                kind: BytecodeExportKind::Value,
            },
        ],
    };
    assert!(duplicate.encode(&mut Vec::new()).is_err());

    let child = BytecodeProto {
        source_name: "child.ela".to_string(),
        name: "inner".to_string(),
        num_params: 1,
        is_vararg: 0,
        max_stack_size: 4,
        flags: 2,
        code: vec![Instruction::make_abc(OP_RETURN, 0, 1, 0).0],
        constants: vec![BytecodeConstant::String("child".to_string())],
        upvalues: vec![BytecodeUpvalue {
            index: 0,
            is_local: 1,
            is_const: 0,
            reserved: 0,
        }],
        line_runs: vec![BytecodeLineRun { line: 7, count: 1 }],
        children: Vec::new(),
    };
    let root = BytecodeProto {
        source_name: "sample.ela".to_string(),
        name: "main".to_string(),
        num_params: 0,
        is_vararg: 0,
        max_stack_size: 8,
        flags: 1,
        code: vec![
            Instruction::make_asbx(OP_LOADI, 0, 42).0,
            Instruction::make_abc(OP_SETFIELD, 0, 7, 0).0,
            Instruction::make_abc(OP_RETURN, 0, 1, 0).0,
        ],
        constants: vec![
            BytecodeConstant::Nil,
            BytecodeConstant::Bool(true),
            BytecodeConstant::Bool(false),
            BytecodeConstant::Int(-123_456_789),
            BytecodeConstant::Float(1.5),
            BytecodeConstant::String("hello".to_string()),
            BytecodeConstant::Type(1),
            BytecodeConstant::String("run".to_string()),
            BytecodeConstant::Type(2),
        ],
        upvalues: Vec::new(),
        line_runs: vec![BytecodeLineRun { line: 1, count: 3 }],
        children: vec![child],
    };
    let proto_payload =
        encode_module_payload(&module_types, &module_exports, &root, false).expect("payload");
    let mut proto_reader = BytecodeReader::new(&proto_payload);
    assert_eq!(
        BytecodeTypeTable::decode(&mut proto_reader).expect("decode payload types"),
        module_types
    );
    assert_eq!(
        BytecodeInterface::decode(&mut proto_reader).expect("decode payload interface"),
        module_exports
    );
    assert_eq!(
        BytecodeProto::decode(&mut proto_reader).expect("decode payload proto"),
        root
    );
    assert!(proto_reader.is_empty());

    let nan_proto = BytecodeProto {
        code: vec![0],
        constants: vec![BytecodeConstant::Float(f64::NAN)],
        ..BytecodeProto::default()
    };
    let mut nan_bytes = Vec::new();
    nan_proto.encode(&mut nan_bytes, false).expect("nan encode");
    let nan_decoded = BytecodeProto::decode(&mut BytecodeReader::new(&nan_bytes)).expect("nan");
    let BytecodeConstant::Float(value) = nan_decoded.constants[0] else {
        panic!("expected float constant");
    };
    assert!(value.is_nan());
    assert_eq!(value.to_bits(), CANONICAL_NAN_BITS);

    let bytecode = encode_container(&proto_payload, 0);
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let closure_value = load_bytecode(&bytecode, &mut alloc, &mut all_objects, &mut pool, 0)
        .expect("load bytecode");
    assert_eq!(closure_value.obj_type(), Some(ObjType::Closure));
    let closure = unsafe { &*closure_value.as_obj().cast::<ObjClosure>() };
    let root_proto = closure.proto;
    assert!(!root_proto.is_null());
    // SAFETY: The loaded closure owns a live root prototype.
    unsafe {
        let loaded = &*root_proto;
        assert_eq!((*loaded.source_name).as_bytes(), b"sample.ela");
        assert_eq!((*loaded.name).as_bytes(), b"main");
        assert_eq!(loaded.code_count, 3);
        assert_eq!(loaded.code_capacity, 3);
        assert_eq!(loaded.const_count, 9);
        assert_eq!(loaded.proto_count, 1);
        assert_eq!(loaded.upvalue_count, 0);
        assert_eq!(loaded.num_params, 0);
        assert_eq!(loaded.max_stack_size, 8);
        assert_eq!(loaded.flags, 1);
        assert_eq!(loaded.line_run_count, 1);
        assert_eq!((*loaded.line_runs).line, 1);
        assert_eq!((*loaded.line_runs).count, 3);
        assert_eq!(*loaded.ic_slots, u32::MAX);
        assert_eq!(*loaded.ic_slots.add(1), u32::MAX);
        assert_eq!(*loaded.ic_slots.add(2), u32::MAX);
        assert_eq!((*loaded.code).0, root.code[0]);
        assert_eq!((*loaded.code.add(1)).0, root.code[1]);
        assert_eq!((*loaded.code.add(2)).0, root.code[2]);
        assert_eq!(*loaded.constants, Value::NIL);
        assert_eq!(*loaded.constants.add(1), Value::TRUE);
        assert_eq!(*loaded.constants.add(2), Value::FALSE);
        assert_eq!((*loaded.constants.add(3)).to_i64(), Some(-123_456_789));
        assert!((*loaded.constants.add(4)).val_equal(Value::from_f64(1.5)));
        let string_value = *loaded.constants.add(5);
        assert_eq!(string_value.obj_type(), Some(ObjType::String));
        assert_eq!(
            (*string_value.as_obj().cast::<ObjString>()).as_bytes(),
            b"hello"
        );
        let type_value = *loaded.constants.add(6);
        assert_eq!(type_value.obj_type(), Some(ObjType::TypeInfo));
        let type_info = &*type_value.as_obj().cast::<ObjTypeInfo>();
        assert_eq!(type_info.tag, TypeTag::Struct);
        assert!(!type_info.struct_type.is_null());
        let descriptor = &*type_info.struct_type;
        assert_eq!((*descriptor.name).as_bytes(), b"Point");
        assert_eq!(descriptor.field_count, 1);
        let field = &*descriptor.fields;
        assert_eq!((*field.name).as_bytes(), b"x");
        assert!(!field.ty.is_null());
        assert_eq!((*field.ty).tag, 3);
        assert_eq!((*field.ty).optional, 0);

        let child = &**loaded.protos;
        assert_eq!((*child.source_name).as_bytes(), b"child.ela");
        assert_eq!((*child.name).as_bytes(), b"inner");
        assert_eq!(child.num_params, 1);
        assert_eq!(child.max_stack_size, 4);
        assert_eq!(child.flags, 2);
        assert_eq!(child.code_count, 1);
        assert_eq!(child.const_count, 1);
        assert_eq!(child.upvalue_count, 1);
        assert_eq!(child.line_run_count, 1);
        assert_eq!((*child.line_runs).line, 7);
        assert_eq!((*child.line_runs).count, 1);
        assert_eq!(*child.ic_slots, u32::MAX);
        assert_eq!((*child.upvalues).index, 0);
        assert_eq!((*child.upvalues).is_local, 1);
        let child_string = *child.constants;
        assert_eq!(
            (*child_string.as_obj().cast::<ObjString>()).as_bytes(),
            b"child"
        );
    }

    {
        let mut context = GcContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let module = GcModule::new();
        context.roots.push(closure_value);
        module
            .collect(&mut context, &[])
            .expect("collect loaded bytecode");
        // SAFETY: The rooted closure keeps its descriptors and type infos alive.
        let type_pointer = unsafe {
            let loaded = &*root_proto;
            let type_value = *loaded.constants.add(6);
            let type_info = &*type_value.as_obj().cast::<ObjTypeInfo>();
            let field = &*(*type_info.struct_type).fields;
            (field.ty as *mut u8)
                .sub(core::mem::offset_of!(ObjTypeInfo, tag))
                .cast::<GcHeader>()
        };
        // SAFETY: `all_objects` is the live object list after collection.
        let remaining: Vec<*mut GcHeader> = unsafe {
            let mut pointers = Vec::new();
            let mut current = *context.all_objects;
            while !current.is_null() {
                pointers.push(current);
                current = (*current).next;
            }
            pointers
        };
        assert!(remaining.contains(&type_pointer));
        context.roots.clear();
        module.collect(&mut context, &[]).expect("collect all");
        assert!((*context.all_objects).is_null());
    }
    pool.clear_buckets(&mut alloc);
    assert_eq!(alloc.bytes_allocated, 0);
}

#[test]
fn stripped_bytecode_has_zero_line_runs_and_empty_names_and_loads_successfully() {
    let child = BytecodeProto {
        source_name: "child.ela".to_string(),
        name: "inner".to_string(),
        num_params: 1,
        is_vararg: 0,
        max_stack_size: 4,
        flags: 2,
        code: vec![Instruction::make_abc(OP_RETURN, 0, 1, 0).0],
        constants: vec![BytecodeConstant::Nil],
        upvalues: vec![BytecodeUpvalue {
            index: 0,
            is_local: 1,
            is_const: 0,
            reserved: 0,
        }],
        line_runs: vec![BytecodeLineRun { line: 9, count: 1 }],
        children: Vec::new(),
    };
    let root = BytecodeProto {
        source_name: "module.ela".to_string(),
        name: "module".to_string(),
        num_params: 0,
        is_vararg: 0,
        max_stack_size: 2,
        flags: 1,
        code: vec![Instruction::make_abc(OP_RETURN, 0, 1, 0).0],
        constants: vec![BytecodeConstant::Bool(true)],
        upvalues: Vec::new(),
        line_runs: vec![BytecodeLineRun { line: 1, count: 1 }],
        children: vec![child],
    };
    let types = BytecodeTypeTable::default();
    let interface = BytecodeInterface::default();
    let payload = encode_module_payload(&types, &interface, &root, true).expect("strip payload");
    let container = encode_container(&payload, FLAG_STRIP_DEBUG_INFO);
    let header = BytecodeHeader::decode(&container[..HEADER_SIZE]).expect("header");
    assert!(header.is_stripped());
    let mut reader = BytecodeReader::new(&payload);
    assert_eq!(
        BytecodeTypeTable::decode(&mut reader).expect("types"),
        types
    );
    assert_eq!(
        BytecodeInterface::decode(&mut reader).expect("interface"),
        interface
    );
    let loaded = BytecodeProto::decode(&mut reader).expect("stripped proto");
    assert!(reader.is_empty());
    assert!(loaded.source_name.is_empty());
    assert!(loaded.name.is_empty());
    assert!(loaded.line_runs.is_empty());
    assert_eq!(loaded.code, root.code);
    assert_eq!(loaded.constants, root.constants);
    assert_eq!(loaded.upvalues, root.upvalues);
    assert_eq!(loaded.children.len(), 1);
    assert!(loaded.children[0].source_name.is_empty());
    assert!(loaded.children[0].name.is_empty());
    assert!(loaded.children[0].line_runs.is_empty());
    assert_eq!(
        loaded.children[0].code,
        vec![Instruction::make_abc(OP_RETURN, 0, 1, 0).0]
    );
    assert_eq!(
        loaded.children[0].upvalues,
        vec![BytecodeUpvalue {
            index: 0,
            is_local: 1,
            is_const: 0,
            reserved: 0,
        }]
    );

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let closure_value = load_bytecode(&container, &mut alloc, &mut all_objects, &mut pool, 0)
        .expect("load stripped bytecode");
    let closure = unsafe { &*closure_value.as_obj().cast::<ObjClosure>() };
    // SAFETY: The loaded stripped closure owns a live root prototype.
    unsafe {
        let root_proto = &*closure.proto;
        assert!(root_proto.source_name.is_null());
        assert!(root_proto.name.is_null());
        assert_eq!(root_proto.line_run_count, 0);
        assert!(root_proto.line_runs.is_null());
        assert_eq!(root_proto.code_count, 1);
        assert_eq!(root_proto.const_count, 1);
        let child = &**root_proto.protos;
        assert!(child.source_name.is_null());
        assert!(child.name.is_null());
        assert_eq!(child.line_run_count, 0);
        assert!(child.line_runs.is_null());
        assert_eq!(child.code_count, 1);
        assert_eq!(child.upvalue_count, 1);
    }
    {
        let mut context = GcContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let module = GcModule::new();
        context.roots.push(closure_value);
        module
            .collect(&mut context, &[])
            .expect("collect stripped loaded bytecode");
        context.roots.clear();
        module
            .collect(&mut context, &[])
            .expect("collect all stripped");
        assert!((*context.all_objects).is_null());
    }
    pool.clear_buckets(&mut alloc);
    assert_eq!(alloc.bytes_allocated, 0);
}
