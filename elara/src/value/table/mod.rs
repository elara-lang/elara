mod hash;
mod meta;

use core::fmt;
use core::ptr::NonNull;

use crate::gc::{GcAllocator, gc_barrier_back_val, gc_barrier_forward};
use crate::status::ElaraStatus;
use crate::types::value_type_name;

use super::{
    GcHeader, ObjString, ObjTable, ObjType, TABLE_FLAG_FROZEN, TABLE_FLAG_WEAK_K,
    TABLE_FLAG_WEAK_V, TableKeyError, Value, validate_table_key,
};

const MAX_METATABLE_DEPTH: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableError {
    pub status: ElaraStatus,
    pub message: String,
}

impl TableError {
    pub(super) fn runtime(message: impl Into<String>) -> Self {
        Self {
            status: ElaraStatus::ErrRuntime,
            message: message.into(),
        }
    }

    pub(super) fn oom() -> Self {
        Self {
            status: ElaraStatus::ErrOom,
            message: "Out of memory".to_string(),
        }
    }
}

impl fmt::Display for TableError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for TableError {}

impl From<TableKeyError> for TableError {
    fn from(error: TableKeyError) -> Self {
        Self {
            status: error.status,
            message: error.message,
        }
    }
}

pub type TableInvoker<'a> = dyn FnMut(Value, &[Value]) -> Result<Value, TableError> + 'a;

fn as_table(value: Value) -> Result<*mut ObjTable, TableError> {
    if !value.is_obj_type(ObjType::Table) {
        return Err(TableError::runtime(format!(
            "Attempt to index {}",
            value_type_name(value)
        )));
    }
    Ok(value.as_obj().cast::<ObjTable>())
}

fn validate_key(key: Value) -> Result<(), TableError> {
    validate_table_key(key)?;
    Ok(())
}

pub(crate) fn metamethod(value: Value, name: &str) -> Option<Value> {
    if !value.is_obj_type(ObjType::Table) {
        return None;
    }
    meta::metamethod(value.as_obj().cast::<ObjTable>(), name)
}

pub(crate) fn named_field(table: *mut ObjTable, name: &str) -> Option<Value> {
    meta::lookup_named(table, name)
}

fn weak_flags(metatable: *mut ObjTable) -> u32 {
    if metatable.is_null() {
        return 0;
    }
    let Some(mode) = meta::lookup_named(metatable, "__mode") else {
        return 0;
    };
    if !mode.is_obj_type(ObjType::String) {
        return 0;
    }
    // SAFETY: The value tag was verified as ObjType::String.
    let bytes = unsafe { (*mode.as_obj().cast::<ObjString>()).as_bytes() };
    match bytes {
        b"k" => TABLE_FLAG_WEAK_K,
        b"v" => TABLE_FLAG_WEAK_V,
        b"kv" => TABLE_FLAG_WEAK_K | TABLE_FLAG_WEAK_V,
        _ => 0,
    }
}

fn weak_value_is_white(value: Value, white: u8) -> bool {
    if !value.is_obj() {
        return false;
    }
    // SAFETY: Object-tagged values point to a live GcHeader.
    unsafe { (*value.as_obj()).gc_color == white }
}

pub(crate) fn evict_weak_entries(table: *mut ObjTable, white: u8) {
    if table.is_null() {
        return;
    }
    // SAFETY: Callers pass a live ObjTable pointer from the GC worklist.
    unsafe {
        let flags = (*table).flags;
        let weak_k = flags & TABLE_FLAG_WEAK_K != 0;
        let weak_v = flags & TABLE_FLAG_WEAK_V != 0;
        if !weak_k && !weak_v {
            return;
        }
        let entries = (*table).entries;
        let mask = (*table).mask as usize;
        if entries.is_null() {
            return;
        }
        let capacity = mask + 1;
        let mut slot = 0usize;
        while slot < capacity {
            let entry = &*entries.add(slot);
            if entry.key.is_nil() {
                slot += 1;
                continue;
            }
            let key_white = weak_k && weak_value_is_white(entry.key, white);
            let value_white = weak_v && weak_value_is_white(entry.value, white);
            if key_white || value_white {
                if hash::remove_slot(table, slot, true).is_err() {
                    break;
                }
            } else {
                slot += 1;
            }
        }
    }
}

pub fn table_from_entries(
    entries: &[(Value, Value)],
    alloc: &mut GcAllocator,
    all_objects: &mut *mut GcHeader,
    gc_color: u8,
) -> Result<Value, TableError> {
    for &(key, _) in entries {
        validate_key(key)?;
    }
    let capacity = entries.len().checked_mul(2).ok_or_else(TableError::oom)?;
    let Some(table) = ObjTable::with_capacity(alloc, all_objects, gc_color, capacity) else {
        return Err(TableError::oom());
    };
    let pointer = table.as_ptr();
    for &(key, value) in entries {
        let hash = key.val_hash();
        if value.is_nil() {
            if let Some(slot) = hash::find_slot_for(pointer, key, hash) {
                hash::remove_slot(pointer, slot, false)?;
            }
            continue;
        }
        if let Some(slot) = hash::find_slot_for(pointer, key, hash) {
            hash::replace_slot(pointer, slot, value);
        } else {
            hash::insert_new(pointer, alloc, key, value, hash, false)?;
        }
    }
    Ok(Value::from_obj(table.cast::<GcHeader>(), ObjType::Table))
}

fn table_get_depth(
    table: Value,
    key: Value,
    invoke: &mut TableInvoker<'_>,
    depth: usize,
) -> Result<Value, TableError> {
    let pointer = as_table(table)?;
    validate_key(key)?;
    let hash = key.val_hash();
    if let Some(slot) = hash::find_slot_for(pointer, key, hash) {
        return Ok(hash::slot_value(pointer, slot));
    }
    let Some(index) = meta::metamethod(pointer, "__index") else {
        return Ok(Value::NIL);
    };
    if index.is_obj_type(ObjType::Table) {
        if depth >= MAX_METATABLE_DEPTH {
            return Err(TableError::runtime("Metatable chain too deep"));
        }
        return table_get_depth(index, key, invoke, depth + 1);
    }
    if meta::is_function_value(index) {
        return invoke(index, &[table, key]);
    }
    Err(TableError::runtime("__index must be a table or function"))
}

pub fn table_get(
    table: Value,
    key: Value,
    invoke: &mut TableInvoker<'_>,
) -> Result<Value, TableError> {
    table_get_depth(table, key, invoke, 0)
}

fn table_set_depth(
    table: Value,
    key: Value,
    value: Value,
    alloc: &mut GcAllocator,
    invoke: &mut TableInvoker<'_>,
    depth: usize,
) -> Result<(), TableError> {
    let pointer = as_table(table)?;
    validate_key(key)?;
    if hash::is_frozen(pointer) {
        return Err(TableError::runtime("Cannot modify frozen table"));
    }
    let hash = key.val_hash();
    if let Some(slot) = hash::find_slot_for(pointer, key, hash) {
        if value.is_nil() {
            hash::remove_slot(pointer, slot, true)?;
        } else {
            hash::replace_slot(pointer, slot, value);
            // SAFETY: `pointer` is a live ObjTable and `value` a live Value.
            unsafe {
                gc_barrier_back_val(pointer.cast::<GcHeader>(), value);
            }
        }
        return Ok(());
    }
    if value.is_nil() {
        return Ok(());
    }
    if let Some(newindex) = meta::metamethod(pointer, "__newindex") {
        if meta::is_function_value(newindex) {
            let _ = invoke(newindex, &[table, key, value])?;
            return Ok(());
        }
        if newindex.is_obj_type(ObjType::Table) {
            if depth >= MAX_METATABLE_DEPTH {
                return Err(TableError::runtime("Metatable chain too deep"));
            }
            return table_set_depth(newindex, key, value, alloc, invoke, depth + 1);
        }
        return Err(TableError::runtime(
            "__newindex must be a table or function",
        ));
    }
    hash::insert_new(pointer, alloc, key, value, hash, true)?;
    // SAFETY: `pointer` is a live ObjTable and `key`/`value` are live Values.
    unsafe {
        gc_barrier_back_val(pointer.cast::<GcHeader>(), key);
        gc_barrier_back_val(pointer.cast::<GcHeader>(), value);
    }
    Ok(())
}

pub fn table_set(
    table: Value,
    key: Value,
    value: Value,
    alloc: &mut GcAllocator,
    invoke: &mut TableInvoker<'_>,
) -> Result<(), TableError> {
    table_set_depth(table, key, value, alloc, invoke, 0)
}

pub fn table_len(table: Value) -> Result<Value, TableError> {
    if !table.is_obj_type(ObjType::Table) {
        return Err(TableError::runtime(format!(
            "Attempt to get length of {}",
            value_type_name(table)
        )));
    }
    let pointer = table.as_obj().cast::<ObjTable>();
    // SAFETY: The value tag was verified as ObjType::Table, so it points to a
    // live ObjTable with an initialized count.
    let count = unsafe { (*pointer).count };
    Ok(Value::from_i48(i64::from(count)))
}

pub fn table_contains(table: Value, key: Value) -> Result<bool, TableError> {
    if !table.is_obj_type(ObjType::Table) {
        return Err(TableError::runtime(format!(
            "Attempt to use 'in' with {} and {}",
            value_type_name(key),
            value_type_name(table)
        )));
    }
    validate_key(key)?;
    let pointer = table.as_obj().cast::<ObjTable>();
    let hash = key.val_hash();
    Ok(hash::find_slot_for(pointer, key, hash).is_some())
}

pub fn table_entries(table: Value) -> Result<Vec<(Value, Value)>, TableError> {
    let pointer = as_table(table)?;
    Ok(hash::entries(pointer))
}

pub fn table_get_named(table: Value, name: &str) -> Result<Option<Value>, TableError> {
    let pointer = as_table(table)?;
    Ok(meta::lookup_named(pointer, name))
}

pub fn table_freeze(table: Value) -> Result<Value, TableError> {
    let pointer = as_table(table)?;
    // SAFETY: `as_table` verified the value is tagged as a live ObjTable.
    unsafe {
        (*pointer).flags |= TABLE_FLAG_FROZEN;
    }
    Ok(table)
}

pub fn table_equal(
    left: Value,
    right: Value,
    invoke: &mut TableInvoker<'_>,
) -> Result<bool, TableError> {
    if !left.is_obj_type(ObjType::Table) || !right.is_obj_type(ObjType::Table) {
        return Ok(false);
    }
    let left_pointer = left.as_obj().cast::<ObjTable>();
    let right_pointer = right.as_obj().cast::<ObjTable>();
    if let Some(eq) =
        meta::metamethod(left_pointer, "__eq").or_else(|| meta::metamethod(right_pointer, "__eq"))
    {
        let result = invoke(eq, &[left, right])?;
        return Ok(result.is_truthy());
    }
    Ok(left.val_equal(right))
}

pub fn table_get_metatable(table: Value) -> Result<Value, TableError> {
    let pointer = as_table(table)?;
    let metatable = meta::metatable(pointer);
    let Some(header) = NonNull::new(metatable.cast::<GcHeader>()) else {
        return Ok(Value::NIL);
    };
    Ok(Value::from_obj(header, ObjType::Table))
}

pub fn table_set_metatable(table: Value, metatable: Value) -> Result<(), TableError> {
    let pointer = as_table(table)?;
    if hash::is_frozen(pointer) {
        return Err(TableError::runtime("Cannot modify frozen table"));
    }
    let new_metatable = if metatable.is_nil() {
        core::ptr::null_mut()
    } else if metatable.is_obj_type(ObjType::Table) {
        metatable.as_obj().cast::<ObjTable>()
    } else {
        return Err(TableError::runtime("Metatable must be a table or nil"));
    };
    meta::set_metatable(pointer, new_metatable);
    // SAFETY: `pointer` is a live ObjTable and `metatable` a live Value.
    unsafe {
        gc_barrier_forward(pointer.cast::<GcHeader>(), metatable);
    }
    let weak = weak_flags(new_metatable);
    // SAFETY: `table` points to a live ObjTable and `pointer` is its address.
    unsafe {
        let table = &mut *pointer;
        table.flags = (table.flags & !(TABLE_FLAG_WEAK_K | TABLE_FLAG_WEAK_V)) | weak;
    }
    Ok(())
}
