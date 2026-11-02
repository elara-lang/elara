use core::ptr::null_mut;

use crate::compiler::ObjProto;
use crate::gc::gc_barrier_back_val;
use crate::value::{
    MapEntry, ObjEnum, ObjString, ObjStruct, ObjTable, ObjType, TABLE_FLAG_FROZEN, Value,
};
use crate::vm::RaisedError;

fn ic_read(proto: *mut ObjProto, pc: usize) -> u32 {
    // SAFETY: Callers pass a live ObjProto for an executed instruction index.
    unsafe {
        if (*proto).ic_slots.is_null() {
            0
        } else {
            *(*proto).ic_slots.add(pc)
        }
    }
}

fn ic_write(proto: *mut ObjProto, pc: usize, value: u32) {
    // SAFETY: Callers pass a live ObjProto and a valid instruction offset.
    unsafe {
        if !(*proto).ic_slots.is_null() {
            *(*proto).ic_slots.add(pc) = value;
        }
    }
}

fn key_pointer_equal(left: Value, right: Value) -> bool {
    left.is_obj_type(ObjType::String)
        && right.is_obj_type(ObjType::String)
        && left.as_obj() == right.as_obj()
}

fn key_is_interned(key: Value) -> bool {
    if !key.is_obj_type(ObjType::String) {
        return false;
    }
    // SAFETY: The value tag was verified as ObjType::String.
    let pointer = key.as_obj().cast::<ObjString>();
    unsafe { (*pointer).is_interned() }
}

fn field_name_matches(pointer: *mut ObjString, key: &[u8]) -> bool {
    if pointer.is_null() {
        return false;
    }
    // SAFETY: Non-null descriptor name pointers reference live ObjString cells.
    unsafe { (*pointer).as_bytes() == key }
}

fn table_bucket_for_key(table: Value, key: Value) -> Option<u32> {
    if !table.is_obj_type(ObjType::Table) {
        return None;
    }
    // SAFETY: The value tag was verified as ObjType::Table.
    let pointer = table.as_obj().cast::<ObjTable>();
    // SAFETY: The table pointer is live.
    let (entries, mask) = unsafe { ((*pointer).entries, (*pointer).mask) };
    if entries.is_null() {
        return None;
    }
    let mask = mask as usize;
    let capacity = mask + 1;
    let hash = key.val_hash() as usize;
    for offset in 0..capacity {
        let slot = (hash + offset) & mask;
        // SAFETY: `slot <= mask` and entries owns `mask + 1` entries.
        let entry = unsafe { &*entries.add(slot) };
        if entry.key.is_nil() {
            return None;
        }
        if key_pointer_equal(entry.key, key) {
            return Some(slot as u32);
        }
    }
    None
}

impl crate::vm::Vm<'_> {
    fn cached_table_bucket(
        &self,
        proto: *mut ObjProto,
        pc: usize,
        table: Value,
        key: Value,
    ) -> Option<usize> {
        let slot = ic_read(proto, pc);
        if slot == 0 || !table.is_obj_type(ObjType::Table) {
            return None;
        }
        // SAFETY: The value tag was verified as ObjType::Table.
        let pointer = table.as_obj().cast::<ObjTable>();
        // SAFETY: The table pointer is live.
        let (entries, mask) = unsafe { ((*pointer).entries, (*pointer).mask) };
        let index = (slot - 1) as usize;
        if entries.is_null() || index > mask as usize {
            return None;
        }
        // SAFETY: `index <= mask` and entries owns `mask + 1` entries.
        let entry: &MapEntry = unsafe { &*entries.add(index) };
        key_pointer_equal(entry.key, key).then_some(index)
    }

    pub(super) fn ic_table_get(
        &self,
        proto: *mut ObjProto,
        pc: usize,
        table: Value,
        key: Value,
    ) -> Option<Value> {
        let index = self.cached_table_bucket(proto, pc, table, key)?;
        // SAFETY: The value tag was verified as ObjType::Table.
        let pointer = table.as_obj().cast::<ObjTable>();
        // SAFETY: `index` was validated against the live table entries.
        let entry: &MapEntry = unsafe { &*(*pointer).entries.add(index) };
        if entry.value.is_nil() {
            return None;
        }
        Some(entry.value)
    }

    pub(super) fn ic_table_update(
        &mut self,
        proto: *mut ObjProto,
        pc: usize,
        table: Value,
        key: Value,
    ) {
        if !key_is_interned(key) {
            ic_write(proto, pc, 0);
            return;
        }
        let value = table_bucket_for_key(table, key)
            .map(|slot| slot + 1)
            .unwrap_or(0);
        ic_write(proto, pc, value);
    }

    pub(super) fn ic_table_write(
        &mut self,
        proto: *mut ObjProto,
        pc: usize,
        table: Value,
        key: Value,
        value: Value,
    ) -> Result<bool, RaisedError> {
        let Some(slot) = self.ic_table_bucket_index(proto, pc, table, key) else {
            return Ok(false);
        };
        // SAFETY: The value tag was verified by `ic_table_bucket_index`.
        let pointer = table.as_obj().cast::<ObjTable>();
        // SAFETY: `slot` was validated against the live table entries.
        unsafe {
            if (*pointer).flags & TABLE_FLAG_FROZEN != 0 {
                return Err(RaisedError::runtime(
                    "Cannot modify frozen table",
                    Value::NIL,
                ));
            }
            (*((*pointer).entries.add(slot))).value = value;
        }
        Ok(true)
    }

    pub(super) fn ic_table_bucket_index(
        &self,
        proto: *mut ObjProto,
        pc: usize,
        table: Value,
        key: Value,
    ) -> Option<usize> {
        self.cached_table_bucket(proto, pc, table, key)
    }

    pub(super) fn ic_struct_index(
        &self,
        proto: *mut ObjProto,
        pc: usize,
        object: Value,
        key: &[u8],
    ) -> Option<usize> {
        let slot = ic_read(proto, pc);
        if slot == 0 {
            return None;
        }
        let index = (slot - 1) as usize;
        if object.is_obj_type(ObjType::Struct) {
            // SAFETY: The value tag was verified as ObjType::Struct.
            let instance = unsafe { &*object.as_obj().cast::<ObjStruct>() };
            if instance.ty.is_null() {
                return None;
            }
            // SAFETY: The descriptor pointer is live.
            let descriptor = unsafe { &*instance.ty };
            if index >= descriptor.field_count as usize {
                return None;
            }
            // SAFETY: `index < field_count`.
            let field = unsafe { &*descriptor.fields.add(index) };
            if field_name_matches(field.name, key) {
                Some(index)
            } else {
                None
            }
        } else if object.is_obj_type(ObjType::Enum) {
            // SAFETY: The value tag was verified as ObjType::Enum.
            let instance = unsafe { &*object.as_obj().cast::<ObjEnum>() };
            if instance.ty.is_null() {
                return None;
            }
            // SAFETY: The descriptor pointer is live.
            let descriptor = unsafe { &*instance.ty };
            if instance.variant >= descriptor.variant_count as u32 || descriptor.variants.is_null()
            {
                return None;
            }
            // SAFETY: `variant < variant_count`.
            let variant = unsafe { &*descriptor.variants.add(instance.variant as usize) };
            if index >= variant.field_count as usize {
                return None;
            }
            // SAFETY: `index < field_count`.
            let field = unsafe { &*variant.fields.add(index) };
            if field_name_matches(field.name, key) {
                Some(index)
            } else {
                None
            }
        } else {
            None
        }
    }

    pub(super) fn ic_struct_get(
        &self,
        proto: *mut ObjProto,
        pc: usize,
        object: Value,
        key: &[u8],
    ) -> Option<Value> {
        let index = self.ic_struct_index(proto, pc, object, key)?;
        if object.is_obj_type(ObjType::Struct) {
            // SAFETY: The value tag was verified as ObjType::Struct.
            let instance = unsafe { &*object.as_obj().cast::<ObjStruct>() };
            instance.fields().get(index).copied()
        } else {
            // SAFETY: The value tag was verified as ObjType::Enum.
            let instance = unsafe { &*object.as_obj().cast::<ObjEnum>() };
            instance.fields().get(index).copied()
        }
    }

    pub(super) fn ic_struct_write(
        &mut self,
        proto: *mut ObjProto,
        pc: usize,
        object: Value,
        key: &[u8],
        value: Value,
    ) -> Result<Option<()>, crate::vm::RaisedError> {
        let Some(index) = self.ic_struct_index(proto, pc, object, key) else {
            return Ok(None);
        };
        if object.is_obj_type(ObjType::Struct) {
            // SAFETY: The value tag was verified as ObjType::Struct and index
            // was validated against its descriptor field count.
            let instance = unsafe { &mut *object.as_obj().cast::<ObjStruct>() };
            if instance.ty.is_null() {
                return Ok(None);
            }
            // SAFETY: The descriptor pointer is live and index < field_count.
            let field_type = unsafe { (*(*instance.ty).fields.add(index)).ty };
            if let Err(message) = super::type_ops::validate_field_type(value, field_type) {
                return Err(crate::vm::RaisedError::runtime(message, Value::NIL));
            }
            if instance.fields_mut().get_mut(index).is_none() {
                return Ok(None);
            }
            instance.fields_mut()[index] = value;
            // SAFETY: `object` is a live struct and `value` a live Value.
            unsafe {
                gc_barrier_back_val(object.as_obj(), value);
            }
        } else {
            // SAFETY: The value tag was verified as ObjType::Enum and index
            // was validated against the active variant's field count.
            let instance = unsafe { &mut *object.as_obj().cast::<ObjEnum>() };
            if instance.ty.is_null() {
                return Ok(None);
            }
            // SAFETY: The descriptor pointer is live and index is within the
            // active variant's field array.
            let field_type = unsafe {
                let descriptor = &*instance.ty;
                let variant = &*descriptor.variants.add(instance.variant as usize);
                (*variant.fields.add(index)).ty
            };
            if let Err(message) = super::type_ops::validate_field_type(value, field_type) {
                return Err(crate::vm::RaisedError::runtime(message, Value::NIL));
            }
            if instance.fields_mut().get_mut(index).is_none() {
                return Ok(None);
            }
            instance.fields_mut()[index] = value;
            // SAFETY: `object` is a live enum and `value` a live Value.
            unsafe {
                gc_barrier_back_val(object.as_obj(), value);
            }
        }
        Ok(Some(()))
    }

    pub(super) fn ic_struct_update(
        &mut self,
        proto: *mut ObjProto,
        pc: usize,
        object: Value,
        key: &[u8],
    ) {
        let found = if object.is_obj_type(ObjType::Struct) {
            // SAFETY: The value tag was verified as ObjType::Struct.
            let instance = unsafe { &*object.as_obj().cast::<ObjStruct>() };
            if instance.ty.is_null() {
                None
            } else {
                // SAFETY: The descriptor pointer is live.
                let descriptor = unsafe { &*instance.ty };
                let mut found = None;
                for index in 0..descriptor.field_count as usize {
                    // SAFETY: `index < field_count`.
                    let field = unsafe { &*descriptor.fields.add(index) };
                    if field_name_matches(field.name, key) {
                        found = Some(index);
                        break;
                    }
                }
                found
            }
        } else if object.is_obj_type(ObjType::Enum) {
            // SAFETY: The value tag was verified as ObjType::Enum.
            let instance = unsafe { &*object.as_obj().cast::<ObjEnum>() };
            if instance.ty.is_null() {
                None
            } else {
                // SAFETY: The descriptor pointer is live.
                let descriptor = unsafe { &*instance.ty };
                let mut found = None;
                if instance.variant < descriptor.variant_count as u32
                    && !descriptor.variants.is_null()
                {
                    // SAFETY: `variant < variant_count`.
                    let variant = unsafe { &*descriptor.variants.add(instance.variant as usize) };
                    for index in 0..variant.field_count as usize {
                        // SAFETY: `index < field_count`.
                        let field = unsafe { &*variant.fields.add(index) };
                        if field_name_matches(field.name, key) {
                            found = Some(index);
                            break;
                        }
                    }
                }
                found
            }
        } else {
            None
        };
        ic_write(proto, pc, found.map(|i| i as u32 + 1).unwrap_or(0));
    }

    pub(super) fn ic_method_table(&self, object: Value) -> Option<Value> {
        let methods = if object.is_obj_type(ObjType::Struct) {
            // SAFETY: The value tag was verified as ObjType::Struct.
            let instance = unsafe { &*object.as_obj().cast::<ObjStruct>() };
            if instance.ty.is_null() {
                null_mut()
            } else {
                // SAFETY: The descriptor pointer is live.
                unsafe { (*instance.ty).methods }
            }
        } else if object.is_obj_type(ObjType::Enum) {
            // SAFETY: The value tag was verified as ObjType::Enum.
            let instance = unsafe { &*object.as_obj().cast::<ObjEnum>() };
            if instance.ty.is_null() {
                null_mut()
            } else {
                // SAFETY: The descriptor pointer is live.
                unsafe { (*instance.ty).methods }
            }
        } else {
            null_mut()
        };
        if methods.is_null() {
            return None;
        }
        let header = core::ptr::NonNull::new(methods.cast::<crate::value::GcHeader>())?;
        Some(Value::from_obj(header, ObjType::Table))
    }
}
