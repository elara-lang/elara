use super::codec::{BytecodeError, BytecodeReader};
use super::header::{write_f64_le, write_i64_le, write_u16_le, write_u32_le};

pub const CANONICAL_NAN_BITS: u64 = 0x7FF8_0000_0000_0000;

fn write_bytes_u16(out: &mut Vec<u8>, bytes: &[u8], max_len: usize) -> Result<(), BytecodeError> {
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

fn read_bytes_u16(
    reader: &mut BytecodeReader<'_>,
    max_len: usize,
) -> Result<String, BytecodeError> {
    let len = usize::from(reader.read_u16()?);
    if len > max_len {
        return Err(BytecodeError::new("Name too long"));
    }
    let bytes = reader.read_bytes(len)?;
    String::from_utf8(bytes.to_vec()).map_err(|_| BytecodeError::new("Invalid UTF-8 name"))
}

fn write_constant(out: &mut Vec<u8>, constant: &BytecodeConstant) -> Result<(), BytecodeError> {
    match constant {
        BytecodeConstant::Nil => out.push(0x00),
        BytecodeConstant::Bool(value) => {
            out.push(0x01);
            out.push(u8::from(*value));
        }
        BytecodeConstant::Int(value) => {
            out.push(0x02);
            write_i64_le(out, *value);
        }
        BytecodeConstant::Float(value) => {
            out.push(0x03);
            let canonical = if value.is_nan() {
                f64::from_bits(CANONICAL_NAN_BITS)
            } else {
                *value
            };
            write_f64_le(out, canonical);
        }
        BytecodeConstant::String(value) => {
            out.push(0x04);
            let bytes = value.as_bytes();
            let len = u32::try_from(bytes.len())
                .map_err(|_| BytecodeError::new("String constant too large"))?;
            write_u32_le(out, len);
            out.extend_from_slice(bytes);
        }
        BytecodeConstant::Type(index) => {
            out.push(0x05);
            write_u32_le(out, *index);
        }
    }
    Ok(())
}

fn read_constant(reader: &mut BytecodeReader<'_>) -> Result<BytecodeConstant, BytecodeError> {
    match reader.read_u8()? {
        0x00 => Ok(BytecodeConstant::Nil),
        0x01 => match reader.read_u8()? {
            0 => Ok(BytecodeConstant::Bool(false)),
            1 => Ok(BytecodeConstant::Bool(true)),
            _ => Err(BytecodeError::new("Invalid bool constant")),
        },
        0x02 => Ok(BytecodeConstant::Int(reader.read_i64()?)),
        0x03 => {
            let value = reader.read_f64()?;
            Ok(BytecodeConstant::Float(if value.is_nan() {
                f64::from_bits(CANONICAL_NAN_BITS)
            } else {
                value
            }))
        }
        0x04 => {
            let len = usize::try_from(reader.read_u32()?).map_err(|_| BytecodeError::eof())?;
            let bytes = reader.read_bytes(len)?;
            let value = String::from_utf8(bytes.to_vec())
                .map_err(|_| BytecodeError::new("Invalid UTF-8 string constant"))?;
            Ok(BytecodeConstant::String(value))
        }
        0x05 => Ok(BytecodeConstant::Type(reader.read_u32()?)),
        tag => Err(BytecodeError::new(format!(
            "Unknown constant tag 0x{tag:02X}"
        ))),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum BytecodeConstant {
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
    Type(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BytecodeUpvalue {
    pub index: u8,
    pub is_local: u8,
    pub is_const: u8,
    pub reserved: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BytecodeLineRun {
    pub line: u32,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BytecodeProto {
    pub source_name: String,
    pub name: String,
    pub num_params: u8,
    pub is_vararg: u8,
    pub max_stack_size: u8,
    pub flags: u8,
    pub code: Vec<u32>,
    pub constants: Vec<BytecodeConstant>,
    pub upvalues: Vec<BytecodeUpvalue>,
    pub line_runs: Vec<BytecodeLineRun>,
    pub children: Vec<BytecodeProto>,
}

impl BytecodeProto {
    pub fn strip_debug_info(&mut self) {
        self.source_name.clear();
        self.name.clear();
        self.line_runs.clear();
        for child in &mut self.children {
            child.strip_debug_info();
        }
    }

    pub fn encode(&self, out: &mut Vec<u8>, strip_debug: bool) -> Result<(), BytecodeError> {
        let source_name = if strip_debug {
            ""
        } else {
            self.source_name.as_str()
        };
        let name = if strip_debug { "" } else { self.name.as_str() };
        write_bytes_u16(out, source_name.as_bytes(), u16::MAX as usize)?;
        write_bytes_u16(out, name.as_bytes(), u16::MAX as usize)?;
        out.push(self.num_params);
        out.push(self.is_vararg);
        out.push(self.max_stack_size);
        let upvalue_count = u8::try_from(self.upvalues.len())
            .map_err(|_| BytecodeError::new("Too many upvalues (max 255)"))?;
        out.push(upvalue_count);
        out.push(self.flags);
        let code_count = u32::try_from(self.code.len())
            .map_err(|_| BytecodeError::new("Code stream too large"))?;
        write_u32_le(out, code_count);
        for instruction in &self.code {
            write_u32_le(out, *instruction);
        }
        let const_count = u16::try_from(self.constants.len())
            .map_err(|_| BytecodeError::new("Too many constants (max 65535)"))?;
        write_u16_le(out, const_count);
        for constant in &self.constants {
            write_constant(out, constant)?;
        }
        for upvalue in &self.upvalues {
            out.push(upvalue.index);
            out.push(upvalue.is_local);
            out.push(upvalue.is_const);
            out.push(upvalue.reserved);
        }
        if strip_debug {
            write_u32_le(out, 0);
        } else {
            let line_count = u32::try_from(self.line_runs.len())
                .map_err(|_| BytecodeError::new("Line table too large"))?;
            write_u32_le(out, line_count);
            for run in &self.line_runs {
                write_u32_le(out, run.line);
                write_u32_le(out, run.count);
            }
        }
        let child_count = u16::try_from(self.children.len())
            .map_err(|_| BytecodeError::new("Too many child prototypes"))?;
        write_u16_le(out, child_count);
        for child in &self.children {
            child.encode(out, strip_debug)?;
        }
        Ok(())
    }

    pub fn decode(reader: &mut BytecodeReader<'_>) -> Result<Self, BytecodeError> {
        let source_name = read_bytes_u16(reader, u16::MAX as usize)?;
        let name = read_bytes_u16(reader, u16::MAX as usize)?;
        let num_params = reader.read_u8()?;
        let is_vararg = reader.read_u8()?;
        let max_stack_size = reader.read_u8()?;
        let upvalue_count = usize::from(reader.read_u8()?);
        let flags = reader.read_u8()?;
        let code_count = reader.read_u32()?;
        if code_count as usize > reader.remaining() / 4 {
            return Err(BytecodeError::eof());
        }
        let mut code = Vec::with_capacity(code_count as usize);
        for _ in 0..code_count {
            code.push(reader.read_u32()?);
        }
        let const_count = usize::from(reader.read_u16()?);
        let mut constants = Vec::with_capacity(const_count);
        for _ in 0..const_count {
            constants.push(read_constant(reader)?);
        }
        let mut upvalues = Vec::with_capacity(upvalue_count);
        for _ in 0..upvalue_count {
            upvalues.push(BytecodeUpvalue {
                index: reader.read_u8()?,
                is_local: reader.read_u8()?,
                is_const: reader.read_u8()?,
                reserved: reader.read_u8()?,
            });
        }
        let line_count = reader.read_u32()?;
        if line_count as usize > reader.remaining() / 8 {
            return Err(BytecodeError::eof());
        }
        let mut line_runs = Vec::with_capacity(line_count as usize);
        for _ in 0..line_count {
            line_runs.push(BytecodeLineRun {
                line: reader.read_u32()?,
                count: reader.read_u32()?,
            });
        }
        let child_count = usize::from(reader.read_u16()?);
        let mut children = Vec::with_capacity(child_count);
        for _ in 0..child_count {
            children.push(Self::decode(reader)?);
        }
        Ok(Self {
            source_name,
            name,
            num_params,
            is_vararg,
            max_stack_size,
            flags,
            code,
            constants,
            upvalues,
            line_runs,
            children,
        })
    }
}

pub fn encode_module_payload(
    types: &super::BytecodeTypeTable,
    interface: &super::BytecodeInterface,
    root: &BytecodeProto,
    strip_debug: bool,
) -> Result<Vec<u8>, BytecodeError> {
    let mut payload = Vec::new();
    types.encode(&mut payload)?;
    interface.encode(&mut payload)?;
    root.encode(&mut payload, strip_debug)?;
    Ok(payload)
}
