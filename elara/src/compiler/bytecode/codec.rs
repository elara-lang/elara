use core::fmt;

use super::header::{read_f64_le, read_i64_le, read_u16_le, read_u32_le};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BytecodeError {
    pub message: String,
}

impl BytecodeError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    pub(super) fn eof() -> Self {
        Self::new("Truncated bytecode")
    }
}

impl fmt::Display for BytecodeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for BytecodeError {}

pub struct BytecodeReader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> BytecodeReader<'a> {
    #[must_use]
    pub const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    #[must_use]
    pub const fn offset(&self) -> usize {
        self.offset
    }

    #[must_use]
    pub const fn remaining(&self) -> usize {
        self.bytes.len() - self.offset
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.offset >= self.bytes.len()
    }

    pub fn read_u8(&mut self) -> Result<u8, BytecodeError> {
        let byte = *self.bytes.get(self.offset).ok_or_else(BytecodeError::eof)?;
        self.offset += 1;
        Ok(byte)
    }

    pub fn read_u16(&mut self) -> Result<u16, BytecodeError> {
        let value = read_u16_le(self.bytes, self.offset).ok_or_else(BytecodeError::eof)?;
        self.offset += 2;
        Ok(value)
    }

    pub fn read_u32(&mut self) -> Result<u32, BytecodeError> {
        let value = read_u32_le(self.bytes, self.offset).ok_or_else(BytecodeError::eof)?;
        self.offset += 4;
        Ok(value)
    }

    pub fn read_i64(&mut self) -> Result<i64, BytecodeError> {
        let value = read_i64_le(self.bytes, self.offset).ok_or_else(BytecodeError::eof)?;
        self.offset += 8;
        Ok(value)
    }

    pub fn read_f64(&mut self) -> Result<f64, BytecodeError> {
        let value = read_f64_le(self.bytes, self.offset).ok_or_else(BytecodeError::eof)?;
        self.offset += 8;
        Ok(value)
    }

    pub fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], BytecodeError> {
        let end = self
            .offset
            .checked_add(len)
            .ok_or_else(BytecodeError::eof)?;
        let slice = self
            .bytes
            .get(self.offset..end)
            .ok_or_else(BytecodeError::eof)?;
        self.offset = end;
        Ok(slice)
    }
}
