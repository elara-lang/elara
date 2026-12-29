use core::mem::size_of;
use core::ptr::NonNull;

use crate::gc::GcAllocator;

use super::nan::{GcHeader, ObjType, Value};
use super::string::ObjString;

pub const TABLE_FLAG_FROZEN: u32 = 1 << 0;
pub const TABLE_FLAG_WEAK_K: u32 = 1 << 1;
pub const TABLE_FLAG_WEAK_V: u32 = 1 << 2;
pub const ARRAY_FLAG_FROZEN: u32 = 1 << 0;

unsafe fn link_object(header: *mut GcHeader, all_objects: &mut *mut GcHeader) {
    // SAFETY: `header` points to a freshly allocated, initialized object and
    // is not yet part of the intrusive object list.
    unsafe {
        (*header).next = *all_objects;
        *all_objects = header;
    }
}

#[repr(C, align(8))]
pub struct ObjArray {
    pub header: GcHeader,
    pub data: *mut Value,
    pub len: u32,
    pub capacity: u32,
    pub version: u32,
    pub reserved: u32,
}

impl ObjArray {
    pub fn new(
        alloc: &mut GcAllocator,
        all_objects: &mut *mut GcHeader,
        gc_color: u8,
        capacity: usize,
    ) -> Option<NonNull<Self>> {
        let capacity_u32 = u32::try_from(capacity).ok()?;
        let data_bytes = capacity.checked_mul(size_of::<Value>())?;
        let data = if capacity == 0 {
            core::ptr::null_mut()
        } else {
            let raw = alloc.alloc_bytes(data_bytes)?;
            let data = raw.as_ptr().cast::<Value>();
            // SAFETY: `raw` is aligned for `Value` and holds `capacity` slots.
            unsafe {
                for index in 0..capacity {
                    data.add(index).write(Value::NIL);
                }
            }
            data
        };

        let Some(raw) = alloc.alloc_bytes(size_of::<Self>()) else {
            if !data.is_null() {
                // SAFETY: `data` was allocated with `data_bytes` above.
                unsafe { alloc.free_bytes(data.cast::<u8>(), data_bytes) };
            }
            return None;
        };
        let ptr = raw.as_ptr().cast::<Self>();
        // SAFETY: `raw` is an aligned allocation of `size_of::<Self>()` bytes.
        unsafe {
            ptr.write(Self {
                header: GcHeader::new(ObjType::Array, gc_color),
                data,
                len: 0,
                capacity: capacity_u32,
                version: 0,
                reserved: 0,
            });
            link_object(ptr.cast::<GcHeader>(), all_objects);
            Some(NonNull::new_unchecked(ptr))
        }
    }

    pub fn from_values(
        alloc: &mut GcAllocator,
        all_objects: &mut *mut GcHeader,
        gc_color: u8,
        values: &[Value],
    ) -> Option<NonNull<Self>> {
        let ptr = Self::new(alloc, all_objects, gc_color, values.len())?;
        // SAFETY: `ptr` owns a data buffer with `values.len()` initialized slots.
        unsafe {
            let array = ptr.as_ptr();
            if !values.is_empty() {
                core::ptr::copy_nonoverlapping(values.as_ptr(), (*array).data, values.len());
            }
            (*array).len = values.len() as u32;
        }
        Some(ptr)
    }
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

impl ObjTable {
    pub fn new(
        alloc: &mut GcAllocator,
        all_objects: &mut *mut GcHeader,
        gc_color: u8,
    ) -> Option<NonNull<Self>> {
        Self::with_capacity(alloc, all_objects, gc_color, 0)
    }

    pub fn with_capacity(
        alloc: &mut GcAllocator,
        all_objects: &mut *mut GcHeader,
        gc_color: u8,
        capacity: usize,
    ) -> Option<NonNull<Self>> {
        let (entries, mask, entries_bytes) = if capacity == 0 {
            (core::ptr::null_mut(), 0u32, 0usize)
        } else {
            let normalized = capacity.next_power_of_two().max(4);
            let normalized_u32 = u32::try_from(normalized).ok()?;
            let bytes = normalized.checked_mul(size_of::<MapEntry>())?;
            let raw = alloc.alloc_bytes(bytes)?;
            let entries = raw.as_ptr().cast::<MapEntry>();
            // SAFETY: `entries` has `normalized` initialized MapEntry slots.
            unsafe {
                for index in 0..normalized {
                    entries.add(index).write(MapEntry::EMPTY);
                }
            }
            (entries, normalized_u32 - 1, bytes)
        };

        let Some(raw) = alloc.alloc_bytes(size_of::<Self>()) else {
            if !entries.is_null() {
                // SAFETY: `entries` was allocated with `entries_bytes` above.
                unsafe { alloc.free_bytes(entries.cast::<u8>(), entries_bytes) };
            }
            return None;
        };
        let ptr = raw.as_ptr().cast::<Self>();
        // SAFETY: `raw` is an aligned allocation of `size_of::<Self>()` bytes.
        unsafe {
            ptr.write(Self {
                header: GcHeader::new(ObjType::Table, gc_color),
                entries,
                metatable: core::ptr::null_mut(),
                gclist: core::ptr::null_mut(),
                count: 0,
                mask,
                version: 0,
                flags: 0,
                reserved: [0; 8],
            });
            link_object(ptr.cast::<GcHeader>(), all_objects);
            Some(NonNull::new_unchecked(ptr))
        }
    }

    #[must_use]
    pub const fn capacity(&self) -> usize {
        if self.entries.is_null() {
            0
        } else {
            self.mask as usize + 1
        }
    }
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

    pub fn from_values(
        alloc: &mut GcAllocator,
        all_objects: &mut *mut GcHeader,
        gc_color: u8,
        values: &[Value],
    ) -> Option<NonNull<Self>> {
        let len = u32::try_from(values.len()).ok()?;
        let total = Self::alloc_size(values.len());
        let raw = alloc.alloc_bytes(total)?;
        let ptr = raw.as_ptr().cast::<Self>();
        // SAFETY: `raw` is an aligned allocation sized for the head and all
        // inline Value slots.
        unsafe {
            ptr.write(Self {
                header: GcHeader::new(ObjType::Tuple, gc_color),
                len,
                reserved: 0,
            });
            let payload = (ptr as *mut u8).add(size_of::<Self>()).cast::<Value>();
            if !values.is_empty() {
                core::ptr::copy_nonoverlapping(values.as_ptr(), payload, values.len());
            }
            link_object(ptr.cast::<GcHeader>(), all_objects);
            Some(NonNull::new_unchecked(ptr))
        }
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

impl FieldDesc {
    #[must_use]
    pub const fn new(name: *mut ObjString, ty: *mut TypeInfo) -> Self {
        Self { name, ty }
    }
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

impl ObjStructType {
    pub fn new(
        alloc: &mut GcAllocator,
        all_objects: &mut *mut GcHeader,
        gc_color: u8,
        name: *mut ObjString,
        fields: &[FieldDesc],
    ) -> Option<NonNull<Self>> {
        let field_count = u16::try_from(fields.len()).ok()?;
        let (fields_ptr, fields_bytes) = if fields.is_empty() {
            (core::ptr::null_mut(), 0usize)
        } else {
            let bytes = fields.len().checked_mul(size_of::<FieldDesc>())?;
            let raw = alloc.alloc_bytes(bytes)?;
            let ptr = raw.as_ptr().cast::<FieldDesc>();
            // SAFETY: `ptr` has room for `fields.len()` FieldDesc values.
            unsafe { core::ptr::copy_nonoverlapping(fields.as_ptr(), ptr, fields.len()) };
            (ptr, bytes)
        };

        let Some(raw) = alloc.alloc_bytes(size_of::<Self>()) else {
            if !fields_ptr.is_null() {
                // SAFETY: `fields_ptr` was allocated with `fields_bytes` above.
                unsafe { alloc.free_bytes(fields_ptr.cast::<u8>(), fields_bytes) };
            }
            return None;
        };
        let ptr = raw.as_ptr().cast::<Self>();
        // SAFETY: `raw` is an aligned allocation of `size_of::<Self>()` bytes.
        unsafe {
            ptr.write(Self {
                header: GcHeader::new(ObjType::StructType, gc_color),
                name,
                fields: fields_ptr,
                methods: core::ptr::null_mut(),
                field_count,
                reserved: [0; 6],
            });
            link_object(ptr.cast::<GcHeader>(), all_objects);
            Some(NonNull::new_unchecked(ptr))
        }
    }
}

#[repr(C, align(8))]
pub struct VariantDesc {
    pub name: *mut ObjString,
    pub fields: *mut FieldDesc,
    pub field_count: u16,
    pub reserved: [u8; 6],
}

impl VariantDesc {
    #[must_use]
    pub const fn new(name: *mut ObjString, fields: *mut FieldDesc, field_count: u16) -> Self {
        Self {
            name,
            fields,
            field_count,
            reserved: [0; 6],
        }
    }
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
    pub fn new(
        alloc: &mut GcAllocator,
        all_objects: &mut *mut GcHeader,
        gc_color: u8,
        name: *mut ObjString,
        variants: &[VariantDesc],
    ) -> Option<NonNull<Self>> {
        let variant_count = u16::try_from(variants.len()).ok()?;
        let (variants_ptr, variants_bytes) = if variants.is_empty() {
            (core::ptr::null_mut(), 0usize)
        } else {
            let bytes = variants.len().checked_mul(size_of::<VariantDesc>())?;
            let raw = alloc.alloc_bytes(bytes)?;
            let ptr = raw.as_ptr().cast::<VariantDesc>();
            // SAFETY: `ptr` has room for `variants.len()` VariantDesc values.
            unsafe {
                core::ptr::copy_nonoverlapping(variants.as_ptr(), ptr, variants.len());
            }
            (ptr, bytes)
        };

        let Some(raw) = alloc.alloc_bytes(size_of::<Self>()) else {
            if !variants_ptr.is_null() {
                // SAFETY: `variants_ptr` was allocated with `variants_bytes` above.
                unsafe { alloc.free_bytes(variants_ptr.cast::<u8>(), variants_bytes) };
            }
            return None;
        };
        let ptr = raw.as_ptr().cast::<Self>();
        // SAFETY: `raw` is an aligned allocation of `size_of::<Self>()` bytes.
        unsafe {
            ptr.write(Self {
                header: GcHeader::new(ObjType::EnumType, gc_color),
                name,
                variants: variants_ptr,
                methods: core::ptr::null_mut(),
                variant_count,
                reserved: [0; 6],
            });
            link_object(ptr.cast::<GcHeader>(), all_objects);
            Some(NonNull::new_unchecked(ptr))
        }
    }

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
    pub fn new(
        alloc: &mut GcAllocator,
        all_objects: &mut *mut GcHeader,
        gc_color: u8,
        ty: NonNull<ObjStructType>,
    ) -> Option<NonNull<Self>> {
        // SAFETY: `ty` is a live ObjStructType descriptor.
        let field_count = unsafe { (*ty.as_ptr()).field_count as usize };
        let total = Self::alloc_size(field_count);
        let raw = alloc.alloc_bytes(total)?;
        let ptr = raw.as_ptr().cast::<Self>();
        // SAFETY: `raw` is aligned and sized for the head plus `field_count`
        // inline field Values.
        unsafe {
            ptr.write(Self {
                header: GcHeader::new(ObjType::Struct, gc_color),
                ty: ty.as_ptr(),
            });
            let fields = (ptr as *mut u8).add(size_of::<Self>()).cast::<Value>();
            for index in 0..field_count {
                fields.add(index).write(Value::NIL);
            }
            link_object(ptr.cast::<GcHeader>(), all_objects);
            Some(NonNull::new_unchecked(ptr))
        }
    }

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

    #[must_use]
    pub fn fields_mut(&mut self) -> &mut [Value] {
        let count = self.field_count();
        // SAFETY: The instance owns `count` mutable inline Value slots.
        unsafe { core::slice::from_raw_parts_mut(self.fields_ptr().cast_mut(), count) }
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
    pub fn new(
        alloc: &mut GcAllocator,
        all_objects: &mut *mut GcHeader,
        gc_color: u8,
        ty: NonNull<ObjEnumType>,
        variant: u32,
    ) -> Option<NonNull<Self>> {
        // SAFETY: `ty` is a live ObjEnumType descriptor.
        let type_ref = unsafe { &*ty.as_ptr() };
        if variant >= type_ref.variant_count as u32 {
            return None;
        }
        let field_count = type_ref.variant_field_count(variant);
        let total = Self::alloc_size(field_count);
        let raw = alloc.alloc_bytes(total)?;
        let ptr = raw.as_ptr().cast::<Self>();
        // SAFETY: `raw` is aligned and sized for the head plus the selected
        // variant's inline payload Values.
        unsafe {
            ptr.write(Self {
                header: GcHeader::new(ObjType::Enum, gc_color),
                ty: ty.as_ptr(),
                variant,
                reserved: 0,
            });
            let fields = (ptr as *mut u8).add(size_of::<Self>()).cast::<Value>();
            for index in 0..field_count {
                fields.add(index).write(Value::NIL);
            }
            link_object(ptr.cast::<GcHeader>(), all_objects);
            Some(NonNull::new_unchecked(ptr))
        }
    }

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

    #[must_use]
    pub fn fields_mut(&mut self) -> &mut [Value] {
        let count = self.field_count();
        // SAFETY: The instance owns `count` mutable inline payload slots.
        unsafe { core::slice::from_raw_parts_mut(self.fields_ptr().cast_mut(), count) }
    }
}

pub type UserdataFinalizer = unsafe fn(data: *mut u8, size: usize);
pub type UserdataTrace = unsafe fn(data: *mut u8);

#[derive(Clone, Copy, Default)]
pub struct UserdataDescriptor {
    pub type_tag: u32,
    pub finalize: Option<UserdataFinalizer>,
    pub trace: Option<UserdataTrace>,
}

#[repr(C, align(8))]
pub struct ObjUserdata {
    pub header: GcHeader,
    pub descriptor: UserdataDescriptor,
    pub payload: *mut u8,
    pub size: usize,
}

impl ObjUserdata {
    pub fn new(
        alloc: &mut GcAllocator,
        all_objects: &mut *mut GcHeader,
        gc_color: u8,
        size: usize,
        descriptor: UserdataDescriptor,
    ) -> Option<NonNull<Self>> {
        let payload = if size == 0 {
            core::ptr::null_mut()
        } else {
            let raw = alloc.alloc_bytes(size)?;
            let pointer = raw.as_ptr().cast::<u8>();
            // SAFETY: `pointer` owns `size` freshly allocated bytes.
            unsafe { core::ptr::write_bytes(pointer, 0, size) };
            pointer
        };
        let Some(raw) = alloc.alloc_bytes(size_of::<Self>()) else {
            if !payload.is_null() {
                // SAFETY: `payload` was allocated with `size` bytes above.
                unsafe { alloc.free_bytes(payload, size) };
            }
            return None;
        };
        let pointer = raw.as_ptr().cast::<Self>();
        // SAFETY: `raw` is an aligned allocation of `size_of::<Self>()` bytes.
        unsafe {
            pointer.write(Self {
                header: GcHeader::new(ObjType::Userdata, gc_color),
                descriptor,
                payload,
                size,
            });
            link_object(pointer.cast::<GcHeader>(), all_objects);
            Some(NonNull::new_unchecked(pointer))
        }
    }

    #[must_use]
    pub const fn size(&self) -> usize {
        self.size
    }

    #[must_use]
    pub fn payload_ptr(&self) -> *mut u8 {
        self.payload
    }
}
