use core::fmt;
use std::collections::{BTreeMap, BTreeSet};

use crate::compiler::bytecode::{
    BYTECODE_MAGIC, BytecodeConstant, BytecodeExportKind, BytecodeHeader, BytecodeInterface,
    BytecodeProto, BytecodeReader, BytecodeType, BytecodeTypeTable, ENDIANNESS_LITTLE, HEADER_SIZE,
    KNOWN_FLAGS, PTR_SIZE_COMPAT, VERSION_MAJOR, VERSION_MINOR, crc32c, read_u16_le, read_u32_le,
};
use crate::compiler::{Instruction, OP_SETFIELD, is_valid_identifier};
use crate::lexer::ELARA_MAX_IDENT_LEN;

pub mod load;
mod proto;

pub use load::{LoadError, load_bytecode};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyError {
    pub message: String,
}

impl VerifyError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for VerifyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for VerifyError {}

#[derive(Debug, Clone, PartialEq)]
pub struct VerifiedBytecode {
    pub header: BytecodeHeader,
    pub types: BytecodeTypeTable,
    pub interface: BytecodeInterface,
    pub root: BytecodeProto,
}

pub fn verify_module(bytes: &[u8]) -> Result<(), VerifyError> {
    verify_and_decode(bytes).map(|_| ())
}

pub fn verify_and_decode(bytes: &[u8]) -> Result<VerifiedBytecode, VerifyError> {
    let (header, payload) = verify_header(bytes)?;
    let mut reader = BytecodeReader::new(payload);
    let types = BytecodeTypeTable::decode(&mut reader)
        .map_err(|error| VerifyError::new(format!("Invalid type table: {}", error.message)))?;
    validate_type_table(&types)?;
    let interface = BytecodeInterface::decode(&mut reader)
        .map_err(|error| VerifyError::new(format!("Invalid interface: {}", error.message)))?;
    let root = BytecodeProto::decode(&mut reader)
        .map_err(|error| VerifyError::new(format!("Invalid prototype: {}", error.message)))?;
    if !reader.is_empty() {
        return Err(VerifyError::new("Trailing bytes in bytecode payload"));
    }
    proto::verify_proto_tree(&root, &types, header.is_stripped())?;
    validate_interface(&interface, &types, &root)?;
    Ok(VerifiedBytecode {
        header,
        types,
        interface,
        root,
    })
}

fn verify_header(bytes: &[u8]) -> Result<(BytecodeHeader, &[u8]), VerifyError> {
    if bytes.len() < HEADER_SIZE {
        return Err(VerifyError::new("Truncated bytecode header"));
    }
    if bytes[0..8] != BYTECODE_MAGIC {
        return Err(VerifyError::new("Bad bytecode magic"));
    }
    if bytes[0x08] != VERSION_MAJOR || bytes[0x09] != VERSION_MINOR {
        return Err(VerifyError::new("Unsupported bytecode version"));
    }
    if bytes[0x0A] != ENDIANNESS_LITTLE {
        return Err(VerifyError::new("Unsupported bytecode endianness"));
    }
    if bytes[0x0B] != PTR_SIZE_COMPAT {
        return Err(VerifyError::new("Unsupported bytecode pointer size"));
    }
    let flags = read_u16_le(bytes, 0x0C).ok_or_else(|| VerifyError::new("Truncated header"))?;
    if flags & !KNOWN_FLAGS != 0 {
        return Err(VerifyError::new("Unknown bytecode flags"));
    }
    if bytes[0x16..0x20].iter().any(|byte| *byte != 0) {
        return Err(VerifyError::new("Non-zero reserved bytecode header bytes"));
    }
    let payload_len =
        read_u32_le(bytes, 0x0E).ok_or_else(|| VerifyError::new("Truncated header"))?;
    if HEADER_SIZE.checked_add(payload_len as usize) != Some(bytes.len()) {
        return Err(VerifyError::new("Payload length mismatch"));
    }
    let payload_crc32c =
        read_u32_le(bytes, 0x12).ok_or_else(|| VerifyError::new("Truncated header"))?;
    let payload = &bytes[HEADER_SIZE..];
    if crc32c(payload) != payload_crc32c {
        return Err(VerifyError::new("Payload CRC32C mismatch"));
    }
    let header = BytecodeHeader {
        version_major: bytes[0x08],
        version_minor: bytes[0x09],
        endianness: bytes[0x0A],
        ptr_size_compat: bytes[0x0B],
        flags,
        payload_len,
        payload_crc32c,
    };
    Ok((header, payload))
}

fn validate_type_table(table: &BytecodeTypeTable) -> Result<(), VerifyError> {
    let count = table.types.len();
    for ty in &table.types {
        validate_type_indices(ty, count)?;
    }
    let mut names = BTreeMap::new();
    for (index, ty) in table.types.iter().enumerate() {
        let name = match ty {
            BytecodeType::Struct { name, .. } | BytecodeType::Enum { name, .. } => name,
            _ => continue,
        };
        if names.insert(name.as_str(), index).is_some() {
            return Err(VerifyError::new(format!("Duplicate type '{name}'")));
        }
    }
    let mut state = vec![0u8; count];
    for index in 0..count {
        if is_value_type(&table.types[index]) && state[index] == 0 {
            visit_value_type(index, table, &mut state)?;
        }
    }
    Ok(())
}

fn validate_type_indices(ty: &BytecodeType, count: usize) -> Result<(), VerifyError> {
    let check = |index: u32| {
        if index as usize >= count {
            Err(VerifyError::new(format!(
                "Type index {index} out of bounds"
            )))
        } else {
            Ok(())
        }
    };
    match ty {
        BytecodeType::Builtin(_) => Ok(()),
        BytecodeType::Optional(element) => check(*element),
        BytecodeType::Tuple(elements) => {
            for element in elements {
                check(*element)?;
            }
            Ok(())
        }
        BytecodeType::Struct { fields, .. } => {
            for field in fields {
                check(field.type_index)?;
            }
            Ok(())
        }
        BytecodeType::Enum { variants, .. } => {
            for variant in variants {
                for field in &variant.fields {
                    check(field.type_index)?;
                }
            }
            Ok(())
        }
    }
}

fn is_value_type(ty: &BytecodeType) -> bool {
    matches!(ty, BytecodeType::Struct { .. } | BytecodeType::Enum { .. })
}

fn type_name(table: &BytecodeTypeTable, index: u32) -> String {
    match table.types.get(index as usize) {
        Some(BytecodeType::Struct { name, .. } | BytecodeType::Enum { name, .. }) => name.clone(),
        _ => format!("type#{index}"),
    }
}

fn collect_value_refs(index: u32, table: &BytecodeTypeTable, out: &mut Vec<u32>) {
    let Some(ty) = table.types.get(index as usize) else {
        return;
    };
    match ty {
        BytecodeType::Optional(element) => collect_value_refs(*element, table, out),
        BytecodeType::Tuple(elements) => {
            for element in elements {
                collect_value_refs(*element, table, out);
            }
        }
        BytecodeType::Builtin(_) => {}
        BytecodeType::Struct { .. } | BytecodeType::Enum { .. } => out.push(index),
    }
}

fn visit_value_type(
    index: usize,
    table: &BytecodeTypeTable,
    state: &mut [u8],
) -> Result<(), VerifyError> {
    state[index] = 1;
    let mut dependencies = Vec::new();
    match &table.types[index] {
        BytecodeType::Struct { fields, .. } => {
            for field in fields {
                collect_value_refs(field.type_index, table, &mut dependencies);
            }
        }
        BytecodeType::Enum { variants, .. } => {
            for variant in variants {
                for field in &variant.fields {
                    collect_value_refs(field.type_index, table, &mut dependencies);
                }
            }
        }
        _ => {}
    }
    for dependency in dependencies {
        let dep = dependency as usize;
        match state[dep] {
            1 => {
                return Err(VerifyError::new(format!(
                    "Recursive by-value type '{}'",
                    type_name(table, dependency)
                )));
            }
            0 => visit_value_type(dep, table, state)?,
            _ => {}
        }
    }
    state[index] = 2;
    Ok(())
}

fn validate_interface(
    interface: &BytecodeInterface,
    types: &BytecodeTypeTable,
    root: &BytecodeProto,
) -> Result<(), VerifyError> {
    let mut seen = BTreeSet::new();
    for export in &interface.exports {
        if export.name.len() > ELARA_MAX_IDENT_LEN || !is_valid_identifier(&export.name) {
            return Err(VerifyError::new(format!(
                "Invalid export name '{}'",
                export.name
            )));
        }
        if !seen.insert(export.name.as_str()) {
            return Err(VerifyError::new(format!(
                "Duplicate export '{}'",
                export.name
            )));
        }
    }
    for export in &interface.exports {
        match &export.kind {
            BytecodeExportKind::Value => {
                let const_index = root.constants.iter().position(|constant| {
                    matches!(constant, BytecodeConstant::String(value) if value == &export.name)
                });
                let Some(const_index) = const_index else {
                    return Err(VerifyError::new(format!(
                        "Value export '{}' is missing from module constants",
                        export.name
                    )));
                };
                let stored = root
                    .code
                    .iter()
                    .take(root.code.len().saturating_sub(1))
                    .any(|word| {
                        let instruction = Instruction(*word);
                        instruction.opcode_raw() == OP_SETFIELD
                            && instruction.a() == 0
                            && usize::from(instruction.b()) == const_index
                    });
                if !stored {
                    return Err(VerifyError::new(format!(
                        "Value export '{}' is not stored into R[0]",
                        export.name
                    )));
                }
            }
            BytecodeExportKind::Type(index) => {
                let Some(ty) = types.types.get(*index as usize) else {
                    return Err(VerifyError::new("Type export index out of bounds"));
                };
                if !matches!(ty, BytecodeType::Struct { .. } | BytecodeType::Enum { .. }) {
                    return Err(VerifyError::new(format!(
                        "Type export '{}' must reference a struct or enum",
                        export.name
                    )));
                }
                let registered = root.constants.iter().any(
                    |constant| matches!(constant, BytecodeConstant::Type(value) if value == index),
                );
                if !registered {
                    return Err(VerifyError::new(format!(
                        "Type export '{}' is missing from module type constants",
                        export.name
                    )));
                }
            }
        }
    }
    Ok(())
}
