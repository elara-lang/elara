use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{TypeExpr, TypeExprKind};
use crate::compiler::{ModuleInterface, is_valid_identifier};
use crate::lexer::ELARA_MAX_IDENT_LEN;
use crate::types::decl::{
    ELARA_MAX_ENUM_VARIANTS, ELARA_MAX_STRUCT_FIELDS, ELARA_MAX_TYPE_NAME, TypeDeclKind,
};

use super::codec::{BytecodeError, BytecodeReader};
use super::header::{write_u16_le, write_u32_le};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum BuiltinTypeTag {
    Any = 0,
    Nil = 1,
    Bool = 2,
    Int = 3,
    Float = 4,
    String = 5,
    Array = 6,
    Table = 7,
    Function = 8,
    Fiber = 9,
    Userdata = 10,
}

impl BuiltinTypeTag {
    #[must_use]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    #[must_use]
    pub const fn from_u8(value: u8) -> Option<Self> {
        Some(match value {
            0 => Self::Any,
            1 => Self::Nil,
            2 => Self::Bool,
            3 => Self::Int,
            4 => Self::Float,
            5 => Self::String,
            6 => Self::Array,
            7 => Self::Table,
            8 => Self::Function,
            9 => Self::Fiber,
            10 => Self::Userdata,
            _ => return None,
        })
    }

    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "any" => Self::Any,
            "nil" => Self::Nil,
            "bool" => Self::Bool,
            "int" => Self::Int,
            "float" => Self::Float,
            "string" => Self::String,
            "array" => Self::Array,
            "table" => Self::Table,
            "function" => Self::Function,
            "fiber" => Self::Fiber,
            "userdata" => Self::Userdata,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BytecodeField {
    pub name: String,
    pub type_index: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BytecodeVariant {
    pub name: String,
    pub fields: Vec<BytecodeField>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BytecodeType {
    Builtin(BuiltinTypeTag),
    Optional(u32),
    Tuple(Vec<u32>),
    Struct {
        name: String,
        fields: Vec<BytecodeField>,
    },
    Enum {
        name: String,
        variants: Vec<BytecodeVariant>,
    },
}

fn write_name(out: &mut Vec<u8>, name: &str, max_len: usize) -> Result<(), BytecodeError> {
    let bytes = name.as_bytes();
    if bytes.len() > max_len {
        return Err(BytecodeError::new("Name too long"));
    }
    write_u16_le(
        out,
        u16::try_from(bytes.len()).map_err(|_| BytecodeError::new("Name too long"))?,
    );
    out.extend_from_slice(bytes);
    Ok(())
}

fn read_name(reader: &mut BytecodeReader<'_>, max_len: usize) -> Result<String, BytecodeError> {
    let len = usize::from(reader.read_u16()?);
    if len > max_len {
        return Err(BytecodeError::new("Name too long"));
    }
    let bytes = reader.read_bytes(len)?;
    String::from_utf8(bytes.to_vec()).map_err(|_| BytecodeError::new("Invalid UTF-8 name"))
}

fn write_fields(out: &mut Vec<u8>, fields: &[BytecodeField]) -> Result<(), BytecodeError> {
    if fields.len() > ELARA_MAX_STRUCT_FIELDS {
        return Err(BytecodeError::new("Too many fields (max 255)"));
    }
    write_u16_le(
        out,
        u16::try_from(fields.len()).map_err(|_| BytecodeError::new("Too many fields (max 255)"))?,
    );
    for field in fields {
        write_name(out, &field.name, ELARA_MAX_TYPE_NAME)?;
        write_u32_le(out, field.type_index);
    }
    Ok(())
}

fn read_fields(reader: &mut BytecodeReader<'_>) -> Result<Vec<BytecodeField>, BytecodeError> {
    let count = usize::from(reader.read_u16()?);
    if count > ELARA_MAX_STRUCT_FIELDS {
        return Err(BytecodeError::new("Too many fields (max 255)"));
    }
    let mut fields = Vec::with_capacity(count);
    for _ in 0..count {
        let name = read_name(reader, ELARA_MAX_TYPE_NAME)?;
        let type_index = reader.read_u32()?;
        fields.push(BytecodeField { name, type_index });
    }
    Ok(fields)
}

impl BytecodeType {
    pub fn encode(&self, out: &mut Vec<u8>) -> Result<(), BytecodeError> {
        match self {
            Self::Builtin(tag) => {
                out.push(0x00);
                out.push(tag.as_u8());
            }
            Self::Optional(element) => {
                out.push(0x01);
                write_u32_le(out, *element);
            }
            Self::Tuple(elements) => {
                out.push(0x02);
                write_u16_le(
                    out,
                    u16::try_from(elements.len())
                        .map_err(|_| BytecodeError::new("Tuple arity too large"))?,
                );
                for element in elements {
                    write_u32_le(out, *element);
                }
            }
            Self::Struct { name, fields } => {
                out.push(0x03);
                write_name(out, name, ELARA_MAX_TYPE_NAME)?;
                write_fields(out, fields)?;
            }
            Self::Enum { name, variants } => {
                out.push(0x04);
                write_name(out, name, ELARA_MAX_TYPE_NAME)?;
                if variants.len() > ELARA_MAX_ENUM_VARIANTS {
                    return Err(BytecodeError::new("Too many variants (max 255)"));
                }
                write_u16_le(
                    out,
                    u16::try_from(variants.len())
                        .map_err(|_| BytecodeError::new("Too many variants (max 255)"))?,
                );
                for variant in variants {
                    write_name(out, &variant.name, ELARA_MAX_TYPE_NAME)?;
                    write_fields(out, &variant.fields)?;
                }
            }
        }
        Ok(())
    }

    pub fn decode(reader: &mut BytecodeReader<'_>) -> Result<Self, BytecodeError> {
        match reader.read_u8()? {
            0x00 => {
                let tag = BuiltinTypeTag::from_u8(reader.read_u8()?)
                    .ok_or_else(|| BytecodeError::new("Invalid builtin type tag"))?;
                Ok(Self::Builtin(tag))
            }
            0x01 => Ok(Self::Optional(reader.read_u32()?)),
            0x02 => {
                let arity = usize::from(reader.read_u16()?);
                let mut elements = Vec::with_capacity(arity);
                for _ in 0..arity {
                    elements.push(reader.read_u32()?);
                }
                Ok(Self::Tuple(elements))
            }
            0x03 => {
                let name = read_name(reader, ELARA_MAX_TYPE_NAME)?;
                let fields = read_fields(reader)?;
                Ok(Self::Struct { name, fields })
            }
            0x04 => {
                let name = read_name(reader, ELARA_MAX_TYPE_NAME)?;
                let variant_count = usize::from(reader.read_u16()?);
                if variant_count > ELARA_MAX_ENUM_VARIANTS {
                    return Err(BytecodeError::new("Too many variants (max 255)"));
                }
                let mut variants = Vec::with_capacity(variant_count);
                for _ in 0..variant_count {
                    let variant_name = read_name(reader, ELARA_MAX_TYPE_NAME)?;
                    let fields = read_fields(reader)?;
                    variants.push(BytecodeVariant {
                        name: variant_name,
                        fields,
                    });
                }
                Ok(Self::Enum { name, variants })
            }
            tag => Err(BytecodeError::new(format!("Unknown type tag 0x{tag:02X}"))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BytecodeTypeTable {
    pub types: Vec<BytecodeType>,
}

impl BytecodeTypeTable {
    pub fn encode(&self, out: &mut Vec<u8>) -> Result<(), BytecodeError> {
        let count = u32::try_from(self.types.len())
            .map_err(|_| BytecodeError::new("Type table too large"))?;
        write_u32_le(out, count);
        for ty in &self.types {
            ty.encode(out)?;
        }
        Ok(())
    }

    pub fn decode(reader: &mut BytecodeReader<'_>) -> Result<Self, BytecodeError> {
        let count = reader.read_u32()?;
        if count as usize > reader.remaining() {
            return Err(BytecodeError::eof());
        }
        let mut types = Vec::with_capacity(count as usize);
        for _ in 0..count {
            types.push(BytecodeType::decode(reader)?);
        }
        Ok(Self { types })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BytecodeExportKind {
    Value,
    Type(u32),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BytecodeExport {
    pub name: String,
    pub kind: BytecodeExportKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BytecodeInterface {
    pub exports: Vec<BytecodeExport>,
}

impl BytecodeInterface {
    pub fn encode(&self, out: &mut Vec<u8>) -> Result<(), BytecodeError> {
        let count = u16::try_from(self.exports.len())
            .map_err(|_| BytecodeError::new("Too many exports (max 65535)"))?;
        let mut seen = BTreeSet::new();
        let mut body = Vec::new();
        for export in &self.exports {
            if !is_valid_identifier(&export.name) {
                return Err(BytecodeError::new(format!(
                    "Invalid export name '{}'",
                    export.name
                )));
            }
            if !seen.insert(export.name.as_str()) {
                return Err(BytecodeError::new(format!(
                    "Duplicate export '{}'",
                    export.name
                )));
            }
            write_name(&mut body, &export.name, ELARA_MAX_IDENT_LEN)?;
            match &export.kind {
                BytecodeExportKind::Value => body.push(0x00),
                BytecodeExportKind::Type(index) => {
                    body.push(0x01);
                    write_u32_le(&mut body, *index);
                }
            }
        }
        write_u16_le(out, count);
        out.extend_from_slice(&body);
        Ok(())
    }

    pub fn decode(reader: &mut BytecodeReader<'_>) -> Result<Self, BytecodeError> {
        let count = usize::from(reader.read_u16()?);
        let mut exports = Vec::with_capacity(count);
        for _ in 0..count {
            let name = read_name(reader, ELARA_MAX_IDENT_LEN)?;
            let kind = match reader.read_u8()? {
                0x00 => BytecodeExportKind::Value,
                0x01 => BytecodeExportKind::Type(reader.read_u32()?),
                tag => {
                    return Err(BytecodeError::new(format!(
                        "Unknown export kind 0x{tag:02X}"
                    )));
                }
            };
            exports.push(BytecodeExport { name, kind });
        }
        Ok(Self { exports })
    }
}

struct TableBuilder<'a> {
    interface: &'a ModuleInterface,
    types: Vec<BytecodeType>,
    named: BTreeMap<String, u32>,
    builtin_indices: BTreeMap<u8, u32>,
    visiting: BTreeSet<String>,
}

impl<'a> TableBuilder<'a> {
    fn new(interface: &'a ModuleInterface) -> Self {
        Self {
            interface,
            types: Vec::new(),
            named: BTreeMap::new(),
            builtin_indices: BTreeMap::new(),
            visiting: BTreeSet::new(),
        }
    }

    fn push_type(&mut self, ty: BytecodeType) -> Result<u32, BytecodeError> {
        let index = u32::try_from(self.types.len())
            .map_err(|_| BytecodeError::new("Type table too large"))?;
        self.types.push(ty);
        Ok(index)
    }

    fn resolve_type_expr(&mut self, ty: &TypeExpr) -> Result<u32, BytecodeError> {
        match &ty.kind {
            TypeExprKind::Named(name) => self.resolve_named(name),
            TypeExprKind::Optional(inner) => {
                let element = self.resolve_type_expr(inner)?;
                self.push_type(BytecodeType::Optional(element))
            }
            TypeExprKind::Tuple(elements) => {
                let mut indices = Vec::with_capacity(elements.len());
                for element in elements {
                    indices.push(self.resolve_type_expr(element)?);
                }
                self.push_type(BytecodeType::Tuple(indices))
            }
        }
    }

    fn resolve_named(&mut self, name: &str) -> Result<u32, BytecodeError> {
        if let Some(&index) = self.named.get(name) {
            return Ok(index);
        }
        if let Some(tag) = BuiltinTypeTag::from_name(name) {
            if let Some(&index) = self.builtin_indices.get(&tag.as_u8()) {
                return Ok(index);
            }
            let index = self.push_type(BytecodeType::Builtin(tag))?;
            self.builtin_indices.insert(tag.as_u8(), index);
            self.named.insert(name.to_string(), index);
            return Ok(index);
        }
        let Some(declaration) = self.interface.types.get(name).cloned() else {
            return Err(BytecodeError::new(format!("Unknown type '{name}'")));
        };
        if !self.visiting.insert(name.to_string()) {
            return Err(BytecodeError::new(format!(
                "Recursive by-value type '{name}'"
            )));
        }
        let result = match declaration.kind {
            TypeDeclKind::Alias(alias) => self.resolve_type_expr(&alias),
            TypeDeclKind::Struct(struct_decl) => {
                let mut fields = Vec::with_capacity(struct_decl.fields.len());
                for field in &struct_decl.fields {
                    fields.push(BytecodeField {
                        name: field.name.clone(),
                        type_index: self.resolve_type_expr(&field.ty)?,
                    });
                }
                self.push_type(BytecodeType::Struct {
                    name: struct_decl.name,
                    fields,
                })
            }
            TypeDeclKind::Enum(enum_decl) => {
                let mut variants = Vec::with_capacity(enum_decl.variants.len());
                for variant in &enum_decl.variants {
                    let mut fields = Vec::with_capacity(variant.fields.len());
                    for field in &variant.fields {
                        fields.push(BytecodeField {
                            name: field.name.clone(),
                            type_index: self.resolve_type_expr(&field.ty)?,
                        });
                    }
                    variants.push(BytecodeVariant {
                        name: variant.name.clone(),
                        fields,
                    });
                }
                self.push_type(BytecodeType::Enum {
                    name: enum_decl.name,
                    variants,
                })
            }
        };
        self.visiting.remove(name);
        let index = result?;
        self.named.insert(name.to_string(), index);
        Ok(index)
    }
}

pub fn encode_module_tables(
    interface: &ModuleInterface,
) -> Result<(BytecodeTypeTable, BytecodeInterface), BytecodeError> {
    let mut builder = TableBuilder::new(interface);
    for (name, declaration) in &interface.types {
        if !matches!(declaration.kind, TypeDeclKind::Alias(_)) {
            builder.resolve_named(name)?;
        }
    }

    let mut exports = Vec::new();
    let mut seen = BTreeSet::new();
    for name in interface.values.keys() {
        if !is_valid_identifier(name) {
            return Err(BytecodeError::new(format!("Invalid export name '{name}'")));
        }
        if !seen.insert(name.clone()) {
            return Err(BytecodeError::new(format!("Duplicate export '{name}'")));
        }
        exports.push(BytecodeExport {
            name: name.clone(),
            kind: BytecodeExportKind::Value,
        });
    }
    for name in &interface.exported_types {
        if !is_valid_identifier(name) {
            return Err(BytecodeError::new(format!("Invalid export name '{name}'")));
        }
        if !seen.insert(name.clone()) {
            return Err(BytecodeError::new(format!("Duplicate export '{name}'")));
        }
        let type_index = builder.resolve_named(name)?;
        if !builder
            .types
            .get(type_index as usize)
            .is_some_and(|ty| matches!(ty, BytecodeType::Struct { .. } | BytecodeType::Enum { .. }))
        {
            return Err(BytecodeError::new(format!(
                "Type export '{name}' must reference a struct or enum"
            )));
        }
        exports.push(BytecodeExport {
            name: name.clone(),
            kind: BytecodeExportKind::Type(type_index),
        });
    }
    Ok((
        BytecodeTypeTable {
            types: builder.types,
        },
        BytecodeInterface { exports },
    ))
}

impl BytecodeTypeTable {
    pub fn from_module_interface(
        interface: &ModuleInterface,
    ) -> Result<(Self, BytecodeInterface), BytecodeError> {
        encode_module_tables(interface)
    }
}
