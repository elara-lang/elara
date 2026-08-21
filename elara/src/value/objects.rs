use core::mem::size_of;

use super::nan::{GcHeader, Value};
use super::string::ObjString;

#[repr(C, align(8))]
pub struct ObjArray {
    pub header: GcHeader,
    pub data: *mut Value,
    pub len: u32,
    pub capacity: u32,
    pub version: u32,
    pub reserved: u32,
}

#[repr(C, align(8))]
#[derive(Debug, Clone, Copy)]
pub struct MapEntry {
    pub key: Value,
    pub value: Value,
    pub hash: u32,
    pub psl: u16,
    pub flags: u16,
}

impl MapEntry {
    pub const EMPTY: Self = Self {
        key: Value::NIL,
        value: Value::NIL,
        hash: 0,
        psl: 0,
        flags: 0,
    };
}

#[repr(C, align(8))]
pub struct ObjTable {
    pub header: GcHeader,
    pub entries: *mut MapEntry,
    pub metatable: *mut ObjTable,
    pub gclist: *mut GcHeader,
    pub count: u32,
    pub mask: u32,
    pub version: u32,
    pub flags: u32,
    pub reserved: [u8; 8],
}

#[repr(C, align(8))]
pub struct ObjTuple {
    pub header: GcHeader,
    pub len: u32,
    pub reserved: u32,
}

impl ObjTuple {
    #[must_use]
    pub const fn alloc_size(len: usize) -> usize {
        size_of::<Self>() + len * size_of::<Value>()
    }

    #[must_use]
    pub fn values_ptr(&self) -> *const Value {
        // SAFETY: Tuple payload values immediately follow the fixed head.
        unsafe { (self as *const Self).add(1).cast::<Value>() }
    }

    #[must_use]
    pub fn values(&self) -> &[Value] {
        // SAFETY: `len` Values are stored inline immediately after the head
        // and are never mutated after construction.
        unsafe { core::slice::from_raw_parts(self.values_ptr(), self.len as usize) }
    }
}

#[repr(C, align(8))]
pub struct TypeInfo {
    pub tag: u8,
    pub optional: u8,
    pub reserved: [u8; 6],
}

#[repr(C, align(8))]
pub struct FieldDesc {
    pub name: *mut ObjString,
    pub ty: *mut TypeInfo,
}

#[repr(C, align(8))]
pub struct ObjStructType {
    pub header: GcHeader,
    pub name: *mut ObjString,
    pub fields: *mut FieldDesc,
    pub methods: *mut ObjTable,
    pub field_count: u16,
    pub reserved: [u8; 6],
}

#[repr(C, align(8))]
pub struct VariantDesc {
    pub name: *mut ObjString,
    pub fields: *mut FieldDesc,
    pub field_count: u16,
    pub reserved: [u8; 6],
}

#[repr(C, align(8))]
pub struct ObjEnumType {
    pub header: GcHeader,
    pub name: *mut ObjString,
    pub variants: *mut VariantDesc,
    pub methods: *mut ObjTable,
    pub variant_count: u16,
    pub reserved: [u8; 6],
}

impl ObjEnumType {
    #[must_use]
    pub fn variant_field_count(&self, variant: u32) -> usize {
        if variant >= self.variant_count as u32 || self.variants.is_null() {
            return 0;
        }
        // SAFETY: `variant < variant_count` and `variants` is non-null,
        // so the indexed VariantDesc lies within the descriptor array.
        unsafe { (*self.variants.add(variant as usize)).field_count as usize }
    }
}

#[repr(C, align(8))]
pub struct ObjStruct {
    pub header: GcHeader,
    pub ty: *mut ObjStructType,
}

impl ObjStruct {
    #[must_use]
    pub const fn alloc_size(field_count: usize) -> usize {
        size_of::<Self>() + field_count * size_of::<Value>()
    }

    #[must_use]
    pub fn fields_ptr(&self) -> *const Value {
        // SAFETY: Struct field values immediately follow the fixed head.
        unsafe { (self as *const Self).add(1).cast::<Value>() }
    }

    #[must_use]
    pub fn field_count(&self) -> usize {
        if self.ty.is_null() {
            return 0;
        }
        // SAFETY: `ty` is non-null and points to the struct descriptor that
        // governs this instance's inline field payload.
        unsafe { (*self.ty).field_count as usize }
    }

    #[must_use]
    pub fn fields(&self) -> &[Value] {
        // SAFETY: The instance was allocated with `field_count` inline Values
        // matching its descriptor.
        unsafe { core::slice::from_raw_parts(self.fields_ptr(), self.field_count()) }
    }
}

#[repr(C, align(8))]
pub struct ObjEnum {
    pub header: GcHeader,
    pub ty: *mut ObjEnumType,
    pub variant: u32,
    pub reserved: u32,
}

impl ObjEnum {
    #[must_use]
    pub const fn alloc_size(field_count: usize) -> usize {
        size_of::<Self>() + field_count * size_of::<Value>()
    }

    #[must_use]
    pub fn fields_ptr(&self) -> *const Value {
        // SAFETY: Enum payload values immediately follow the fixed head.
        unsafe { (self as *const Self).add(1).cast::<Value>() }
    }

    #[must_use]
    pub fn field_count(&self) -> usize {
        if self.ty.is_null() {
            return 0;
        }
        // SAFETY: `ty` is non-null and points to the enum descriptor that
        // governs this instance and its selected variant payload.
        unsafe { (*self.ty).variant_field_count(self.variant) }
    }

    #[must_use]
    pub fn fields(&self) -> &[Value] {
        // SAFETY: The instance was allocated with the selected variant's
        // field count of inline Value slots.
        unsafe { core::slice::from_raw_parts(self.fields_ptr(), self.field_count()) }
    }
}
