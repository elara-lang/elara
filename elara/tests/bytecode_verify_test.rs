use elara::compiler::bytecode::{
    BuiltinTypeTag, BytecodeConstant, BytecodeExport, BytecodeExportKind, BytecodeField,
    BytecodeInterface, BytecodeProto, BytecodeType, BytecodeTypeTable, encode_container,
    encode_module_payload, write_u16_le,
};
use elara::compiler::{Instruction, OP_RETURN, OP_SETFIELD, PROTO_FLAG_MODULE};
use elara::vm::verify::{VerifyError, verify_module};

fn sample_types() -> BytecodeTypeTable {
    BytecodeTypeTable {
        types: vec![
            BytecodeType::Builtin(BuiltinTypeTag::Int),
            BytecodeType::Struct {
                name: "Point".to_string(),
                fields: vec![BytecodeField {
                    name: "x".to_string(),
                    type_index: 0,
                }],
            },
        ],
    }
}

fn sample_interface() -> BytecodeInterface {
    BytecodeInterface {
        exports: vec![
            BytecodeExport {
                name: "run".to_string(),
                kind: BytecodeExportKind::Value,
            },
            BytecodeExport {
                name: "Point".to_string(),
                kind: BytecodeExportKind::Type(1),
            },
        ],
    }
}

fn sample_root() -> BytecodeProto {
    BytecodeProto {
        source_name: "sample.ela".to_string(),
        name: "module".to_string(),
        num_params: 0,
        is_vararg: 0,
        max_stack_size: 2,
        flags: PROTO_FLAG_MODULE,
        code: vec![
            Instruction::make_abc(OP_SETFIELD, 0, 0, 1).0,
            Instruction::make_abc(OP_RETURN, 0, 1, 0).0,
        ],
        constants: vec![
            BytecodeConstant::String("run".to_string()),
            BytecodeConstant::Type(1),
        ],
        upvalues: Vec::new(),
        line_runs: Vec::new(),
        children: Vec::new(),
    }
}

fn valid_bytes() -> Vec<u8> {
    let payload =
        encode_module_payload(&sample_types(), &sample_interface(), &sample_root(), false)
            .expect("payload");
    encode_container(&payload, 0)
}

fn assert_error(bytes: &[u8], expected: &str) -> VerifyError {
    let error = verify_module(bytes).expect_err("expected verify error");
    assert!(
        error.message.contains(expected),
        "expected {expected:?} in {:?}",
        error.message
    );
    error
}

fn bytes_with_raw_interface(interface_bytes: &[u8]) -> Vec<u8> {
    let mut payload = Vec::new();
    BytecodeTypeTable::default()
        .encode(&mut payload)
        .expect("types");
    payload.extend_from_slice(interface_bytes);
    sample_root().encode(&mut payload, false).expect("root");
    encode_container(&payload, 0)
}

#[test]
fn loader_rejects_bad_magic_version_flags_reserved_crc_and_length_mismatch() {
    let valid = valid_bytes();
    assert!(verify_module(&valid).is_ok());

    let mut bad = valid.clone();
    bad[0] ^= 0xFF;
    assert_error(&bad, "Bad bytecode magic");

    let mut bad = valid.clone();
    bad[0x08] = 2;
    assert_error(&bad, "Unsupported bytecode version");

    let mut bad = valid.clone();
    bad[0x0A] = 2;
    assert_error(&bad, "Unsupported bytecode endianness");

    let mut bad = valid.clone();
    bad[0x0B] = 4;
    assert_error(&bad, "Unsupported bytecode pointer size");

    let mut bad = valid.clone();
    bad[0x0C..0x0E].copy_from_slice(&2u16.to_le_bytes());
    assert_error(&bad, "Unknown bytecode flags");

    let mut bad = valid.clone();
    bad[0x16] = 1;
    assert_error(&bad, "reserved bytecode header");

    let mut bad = valid.clone();
    let len = u32::from_le_bytes([bad[0x0E], bad[0x0F], bad[0x10], bad[0x11]]);
    bad[0x0E..0x12].copy_from_slice(&(len + 1).to_le_bytes());
    assert_error(&bad, "Payload length mismatch");

    let mut bad = valid.clone();
    let last = bad.len() - 1;
    bad[last] ^= 0xFF;
    assert_error(&bad, "CRC32C mismatch");
}

#[test]
fn verifier_rejects_recursive_by_value_types_and_invalid_interface_exports() {
    let recursive = BytecodeTypeTable {
        types: vec![BytecodeType::Struct {
            name: "Node".to_string(),
            fields: vec![BytecodeField {
                name: "next".to_string(),
                type_index: 0,
            }],
        }],
    };
    let payload = encode_module_payload(
        &recursive,
        &BytecodeInterface::default(),
        &sample_root(),
        false,
    )
    .expect("recursive payload");
    assert_error(
        &encode_container(&payload, 0),
        "Recursive by-value type 'Node'",
    );

    let duplicate_types = BytecodeTypeTable {
        types: vec![
            BytecodeType::Struct {
                name: "Dup".to_string(),
                fields: Vec::new(),
            },
            BytecodeType::Struct {
                name: "Dup".to_string(),
                fields: Vec::new(),
            },
        ],
    };
    let payload = encode_module_payload(
        &duplicate_types,
        &BytecodeInterface::default(),
        &sample_root(),
        false,
    )
    .expect("duplicate payload");
    assert_error(&encode_container(&payload, 0), "Duplicate type 'Dup'");

    let out_of_bounds = BytecodeTypeTable {
        types: vec![BytecodeType::Struct {
            name: "Bad".to_string(),
            fields: vec![BytecodeField {
                name: "x".to_string(),
                type_index: 99,
            }],
        }],
    };
    let payload = encode_module_payload(
        &out_of_bounds,
        &BytecodeInterface::default(),
        &sample_root(),
        false,
    )
    .expect("oob payload");
    assert_error(
        &encode_container(&payload, 0),
        "Type index 99 out of bounds",
    );

    let missing_value = BytecodeInterface {
        exports: vec![BytecodeExport {
            name: "missing".to_string(),
            kind: BytecodeExportKind::Value,
        }],
    };
    let payload = encode_module_payload(&sample_types(), &missing_value, &sample_root(), false)
        .expect("missing value payload");
    assert_error(&encode_container(&payload, 0), "Value export 'missing'");

    let builtin_type_export = BytecodeInterface {
        exports: vec![BytecodeExport {
            name: "Int".to_string(),
            kind: BytecodeExportKind::Type(0),
        }],
    };
    let payload =
        encode_module_payload(&sample_types(), &builtin_type_export, &sample_root(), false)
            .expect("builtin type export payload");
    assert_error(
        &encode_container(&payload, 0),
        "must reference a struct or enum",
    );

    let mut missing_type_constant = sample_root();
    missing_type_constant.constants = vec![BytecodeConstant::String("run".to_string())];
    let payload = encode_module_payload(
        &sample_types(),
        &sample_interface(),
        &missing_type_constant,
        false,
    )
    .expect("missing type constant payload");
    assert_error(
        &encode_container(&payload, 0),
        "missing from module type constants",
    );

    let mut missing_store = sample_root();
    missing_store.code = vec![Instruction::make_abc(OP_RETURN, 0, 1, 0).0];
    let payload =
        encode_module_payload(&sample_types(), &sample_interface(), &missing_store, false)
            .expect("missing store payload");
    assert_error(&encode_container(&payload, 0), "not stored into R[0]");

    let mut raw_interface = Vec::new();
    write_u16_le(&mut raw_interface, 2);
    for _ in 0..2 {
        write_u16_le(&mut raw_interface, 1);
        raw_interface.push(b'x');
        raw_interface.push(0);
    }
    assert_error(
        &bytes_with_raw_interface(&raw_interface),
        "Duplicate export 'x'",
    );

    let mut raw_interface = Vec::new();
    write_u16_le(&mut raw_interface, 1);
    write_u16_le(&mut raw_interface, 4);
    raw_interface.extend_from_slice(b"1bad");
    raw_interface.push(0);
    assert_error(
        &bytes_with_raw_interface(&raw_interface),
        "Invalid export name '1bad'",
    );
}
