use core::mem::size_of;

use crate::value::nan::GcHeader;

mod intern;
pub use intern::InternPool;

pub const ELARA_SHORT_STR_MAX: usize = 64;
pub const STR_FLAG_INTERNED: u8 = 1 << 0;
pub const STR_FLAG_HAS_HASH: u8 = 1 << 1;

pub const FNV1A_OFFSET_BASIS: u32 = 0x811C_9DC5;
pub const FNV1A_PRIME: u32 = 0x0100_0193;

#[must_use]
pub const fn fnv1a_hash(bytes: &[u8], seed: u32) -> u32 {
    let effective_seed = if seed == 0 { 1 } else { seed };
    let mut hash = FNV1A_OFFSET_BASIS ^ effective_seed;
    let mut index = 0;
    while index < bytes.len() {
        hash ^= bytes[index] as u32;
        hash = hash.wrapping_mul(FNV1A_PRIME);
        index += 1;
    }
    if hash == 0 { 1 } else { hash }
}

#[repr(C, align(8))]
pub struct ObjString {
    pub header: GcHeader,
    pub byte_len: u32,
    pub reserved: u32,
}

impl ObjString {
    #[must_use]
    pub const fn alloc_size(byte_len: usize) -> usize {
        size_of::<Self>() + byte_len + 1
    }

    #[must_use]
    pub fn payload_ptr(&self) -> *const u8 {
        // SAFETY: The object allocation places `byte_len + 1` payload bytes
        // immediately after the fixed ObjString head.
        unsafe { (self as *const Self).add(1).cast::<u8>() }
    }

    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        // SAFETY: `byte_len` bytes of payload follow the head and remain
        // immutable for the lifetime of the string object.
        unsafe { core::slice::from_raw_parts(self.payload_ptr(), self.byte_len as usize) }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(self.as_bytes()).unwrap_or("")
    }

    #[must_use]
    pub const fn is_interned(&self) -> bool {
        (self.header.flags & STR_FLAG_INTERNED) != 0
    }

    #[must_use]
    pub const fn has_hash(&self) -> bool {
        (self.header.flags & STR_FLAG_HAS_HASH) != 0
    }

    pub fn ensure_hash(&mut self) -> u32 {
        if self.has_hash() {
            return self.header.aux_hash;
        }
        let seed = if self.reserved == 0 { 1 } else { self.reserved };
        let hash = fnv1a_hash(self.as_bytes(), seed);
        self.header.aux_hash = hash;
        self.header.flags |= STR_FLAG_HAS_HASH;
        hash
    }
}
