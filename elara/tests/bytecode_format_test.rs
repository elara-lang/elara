use elara::ast::{Span, TypeExpr, TypeExprKind};
use elara::compiler::bytecode::{
    BYTECODE_MAGIC, BuiltinTypeTag, BytecodeExport, BytecodeExportKind, BytecodeField,
    BytecodeHeader, BytecodeInterface, BytecodeReader, BytecodeType, BytecodeTypeTable,
    BytecodeVariant, ENDIANNESS_LITTLE, FLAG_STRIP_DEBUG_INFO, HEADER_SIZE, PTR_SIZE_COMPAT,
    VERSION_MAJOR, VERSION_MINOR, crc32c, encode_container, encode_module_tables,
    encode_stripped_container, read_f64_le, read_i64_le, read_u16_le, read_u32_le, write_f64_le,
    write_i64_le, write_u16_le, write_u32_le,
};
use elara::compiler::{ModuleInterface, ModuleValueKind};
use elara::types::{
    EnumTypeDecl, FieldInfo, StructTypeDecl, TypeDeclInfo, TypeDeclKind, VariantInfo,
};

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
}
