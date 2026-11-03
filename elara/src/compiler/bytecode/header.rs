pub const BYTECODE_MAGIC: [u8; 8] = [0x1B, b'E', b'L', b'A', b'R', b'A', 0x00, 0x00];
pub const HEADER_SIZE: usize = 32;
pub const VERSION_MAJOR: u8 = 1;
pub const VERSION_MINOR: u8 = 0;
pub const ENDIANNESS_LITTLE: u8 = 1;
pub const PTR_SIZE_COMPAT: u8 = 8;
pub const FLAG_STRIP_DEBUG_INFO: u16 = 1 << 0;
pub const KNOWN_FLAGS: u16 = FLAG_STRIP_DEBUG_INFO;
pub const CRC32C_POLY: u32 = 0x82F6_3B78;

#[must_use]
pub fn crc32c(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (CRC32C_POLY & mask);
        }
    }
    !crc
}

pub fn write_u16_le(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub fn write_u32_le(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub fn write_i64_le(out: &mut Vec<u8>, value: i64) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub fn write_f64_le(out: &mut Vec<u8>, value: f64) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[must_use]
pub fn read_u16_le(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset.checked_add(2)?)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

#[must_use]
pub fn read_u32_le(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

#[must_use]
pub fn read_i64_le(bytes: &[u8], offset: usize) -> Option<i64> {
    let slice = bytes.get(offset..offset.checked_add(8)?)?;
    Some(i64::from_le_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ]))
}

#[must_use]
pub fn read_f64_le(bytes: &[u8], offset: usize) -> Option<f64> {
    let slice = bytes.get(offset..offset.checked_add(8)?)?;
    Some(f64::from_le_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ]))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BytecodeHeader {
    pub version_major: u8,
    pub version_minor: u8,
    pub endianness: u8,
    pub ptr_size_compat: u8,
    pub flags: u16,
    pub payload_len: u32,
    pub payload_crc32c: u32,
}

impl BytecodeHeader {
    #[must_use]
    pub fn new(payload: &[u8], flags: u16) -> Self {
        Self {
            version_major: VERSION_MAJOR,
            version_minor: VERSION_MINOR,
            endianness: ENDIANNESS_LITTLE,
            ptr_size_compat: PTR_SIZE_COMPAT,
            flags,
            payload_len: u32::try_from(payload.len()).unwrap_or(u32::MAX),
            payload_crc32c: crc32c(payload),
        }
    }

    #[must_use]
    pub fn stripped(payload: &[u8]) -> Self {
        Self::new(payload, FLAG_STRIP_DEBUG_INFO)
    }

    #[must_use]
    pub const fn is_stripped(&self) -> bool {
        self.flags & FLAG_STRIP_DEBUG_INFO != 0
    }

    #[must_use]
    pub fn encode(&self) -> [u8; HEADER_SIZE] {
        let mut bytes = [0u8; HEADER_SIZE];
        bytes[0..8].copy_from_slice(&BYTECODE_MAGIC);
        bytes[0x08] = self.version_major;
        bytes[0x09] = self.version_minor;
        bytes[0x0A] = self.endianness;
        bytes[0x0B] = self.ptr_size_compat;
        bytes[0x0C..0x0E].copy_from_slice(&self.flags.to_le_bytes());
        bytes[0x0E..0x12].copy_from_slice(&self.payload_len.to_le_bytes());
        bytes[0x12..0x16].copy_from_slice(&self.payload_crc32c.to_le_bytes());
        bytes
    }

    #[must_use]
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < HEADER_SIZE || bytes[0..8] != BYTECODE_MAGIC {
            return None;
        }
        Some(Self {
            version_major: bytes[0x08],
            version_minor: bytes[0x09],
            endianness: bytes[0x0A],
            ptr_size_compat: bytes[0x0B],
            flags: read_u16_le(bytes, 0x0C)?,
            payload_len: read_u32_le(bytes, 0x0E)?,
            payload_crc32c: read_u32_le(bytes, 0x12)?,
        })
    }
}

#[must_use]
pub fn encode_container(payload: &[u8], flags: u16) -> Vec<u8> {
    let header = BytecodeHeader::new(payload, flags);
    let mut bytes = Vec::with_capacity(HEADER_SIZE + payload.len());
    bytes.extend_from_slice(&header.encode());
    bytes.extend_from_slice(payload);
    bytes
}

#[must_use]
pub fn encode_stripped_container(payload: &[u8]) -> Vec<u8> {
    encode_container(payload, FLAG_STRIP_DEBUG_INFO)
}
