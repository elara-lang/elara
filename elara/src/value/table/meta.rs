use crate::value::{ObjString, ObjTable, ObjType, Value};

pub(super) fn metatable(table: *mut ObjTable) -> *mut ObjTable {
    // SAFETY: Every caller passes a pointer to a live ObjTable.
    unsafe { (*table).metatable }
}

pub(super) fn set_metatable(table: *mut ObjTable, metatable: *mut ObjTable) {
    // SAFETY: Every caller passes a pointer to a live ObjTable.
    unsafe { (*table).metatable = metatable };
}

pub(super) fn metamethod(table: *mut ObjTable, name: &str) -> Option<Value> {
    let metatable = metatable(table);
    if metatable.is_null() {
        return None;
    }
    lookup_named(metatable, name)
}

pub(super) fn lookup_named(table: *mut ObjTable, name: &str) -> Option<Value> {
    if table.is_null() {
        return None;
    }
    // SAFETY: A non-null table pointer references a live ObjTable.
    let (entries, mask) = unsafe {
        let table = &*table;
        (table.entries, table.mask)
    };
    if entries.is_null() {
        return None;
    }
    let capacity = mask as usize + 1;
    for slot in 0..capacity {
        // SAFETY: `slot < capacity`, and `entries` owns `capacity`
        // initialized MapEntry slots.
        let entry = unsafe { &*entries.add(slot) };
        if entry.key.is_nil() || !entry.key.is_obj_type(ObjType::String) {
            continue;
        }
        // SAFETY: The key was verified as ObjType::String.
        let bytes = unsafe { (*entry.key.as_obj().cast::<ObjString>()).as_bytes() };
        if bytes == name.as_bytes() {
            return Some(entry.value);
        }
    }
    None
}

pub(super) fn is_function_value(value: Value) -> bool {
    value.is_obj_type(ObjType::Closure) || value.is_obj_type(ObjType::NativeFn)
}
