use core::mem::size_of;

use crate::gc::GcAllocator;

use crate::value::{MapEntry, ObjTable, TABLE_FLAG_FROZEN, Value};

use super::TableError;

fn entries_and_mask(table: *mut ObjTable) -> (*mut MapEntry, u32) {
    // SAFETY: Every caller passes a pointer to a live ObjTable.
    unsafe {
        let table = &*table;
        (table.entries, table.mask)
    }
}

pub(super) fn is_frozen(table: *mut ObjTable) -> bool {
    // SAFETY: Every caller passes a pointer to a live ObjTable.
    unsafe { (*table).flags & TABLE_FLAG_FROZEN != 0 }
}

pub(super) fn find_slot_for(table: *mut ObjTable, key: Value, hash: u32) -> Option<usize> {
    let (entries, mask) = entries_and_mask(table);
    if entries.is_null() {
        return None;
    }
    let capacity = mask as usize + 1;
    let mut index = (hash as usize) & (mask as usize);
    let mut distance = 0usize;
    while distance < capacity {
        // SAFETY: `entries` owns `capacity` initialized MapEntry slots.
        let entry = unsafe { &*entries.add(index) };
        if entry.key.is_nil() {
            return None;
        }
        if (entry.psl as usize) < distance {
            return None;
        }
        if entry.hash == hash && entry.key.val_equal(key) {
            return Some(index);
        }
        index = (index + 1) & (mask as usize);
        distance += 1;
    }
    None
}

pub(super) fn slot_value(table: *mut ObjTable, slot: usize) -> Value {
    let (entries, _) = entries_and_mask(table);
    // SAFETY: `slot` was produced by `find_slot_for` for this live table.
    unsafe { (*entries.add(slot)).value }
}

pub(super) fn replace_slot(table: *mut ObjTable, slot: usize, value: Value) {
    let (entries, _) = entries_and_mask(table);
    // SAFETY: `slot` was produced by `find_slot_for` for this live table.
    unsafe { (*entries.add(slot)).value = value }
}

fn insert_entry(entries: *mut MapEntry, capacity: usize, key: Value, value: Value, hash: u32) {
    if entries.is_null() || capacity == 0 {
        return;
    }
    let mask = capacity - 1;
    let mut index = (hash as usize) & mask;
    let mut incoming_key = key;
    let mut incoming_value = value;
    let mut incoming_hash = hash;
    let mut incoming_psl = 0u16;
    loop {
        // SAFETY: `index < capacity` and `entries` owns `capacity` initialized
        // MapEntry slots.
        let slot = unsafe { &mut *entries.add(index) };
        if slot.key.is_nil() {
            *slot = MapEntry {
                key: incoming_key,
                value: incoming_value,
                hash: incoming_hash,
                psl: incoming_psl,
                flags: 0,
            };
            return;
        }
        if slot.hash == incoming_hash && slot.key.val_equal(incoming_key) {
            slot.value = incoming_value;
            return;
        }
        if slot.psl < incoming_psl {
            let displaced = *slot;
            *slot = MapEntry {
                key: incoming_key,
                value: incoming_value,
                hash: incoming_hash,
                psl: incoming_psl,
                flags: 0,
            };
            incoming_key = displaced.key;
            incoming_value = displaced.value;
            incoming_hash = displaced.hash;
            incoming_psl = displaced.psl;
        }
        index = (index + 1) & mask;
        incoming_psl = incoming_psl.saturating_add(1);
    }
}

fn rehash(
    table: *mut ObjTable,
    alloc: &mut GcAllocator,
    requested: usize,
) -> Result<(), TableError> {
    let new_capacity = requested
        .max(4)
        .checked_next_power_of_two()
        .ok_or_else(TableError::oom)?;
    let new_mask = u32::try_from(new_capacity - 1).map_err(|_| TableError::oom())?;
    let bytes = new_capacity
        .checked_mul(size_of::<MapEntry>())
        .ok_or_else(TableError::oom)?;
    let Some(raw) = alloc.alloc_bytes(bytes) else {
        return Err(TableError::oom());
    };
    let new_entries = raw.as_ptr().cast::<MapEntry>();
    // SAFETY: `new_entries` has room for `new_capacity` MapEntry slots.
    unsafe {
        for index in 0..new_capacity {
            new_entries.add(index).write(MapEntry::EMPTY);
        }
    }

    let (old_entries, old_mask) = entries_and_mask(table);
    let old_capacity = if old_entries.is_null() {
        0
    } else {
        old_mask as usize + 1
    };
    if !old_entries.is_null() {
        for slot in 0..old_capacity {
            // SAFETY: `slot < old_capacity`, and `old_entries` owns
            // `old_capacity` initialized MapEntry slots.
            let entry = unsafe { *old_entries.add(slot) };
            if !entry.key.is_nil() {
                insert_entry(
                    new_entries,
                    new_capacity,
                    entry.key,
                    entry.value,
                    entry.hash,
                );
            }
        }
        // SAFETY: `old_entries` was allocated with
        // `old_capacity * size_of::<MapEntry>()` bytes by this allocator.
        unsafe {
            alloc.free_bytes(
                old_entries.cast::<u8>(),
                old_capacity * size_of::<MapEntry>(),
            );
        }
    }
    // SAFETY: `table` points to a live ObjTable and the replacement buffer is
    // fully initialized.
    unsafe {
        let table = &mut *table;
        table.entries = new_entries;
        table.mask = new_mask;
    }
    Ok(())
}

pub(super) fn insert_new(
    table: *mut ObjTable,
    alloc: &mut GcAllocator,
    key: Value,
    value: Value,
    hash: u32,
    bump_version: bool,
) -> Result<(), TableError> {
    let (entries, mask) = entries_and_mask(table);
    let capacity = if entries.is_null() {
        0
    } else {
        mask as usize + 1
    };
    // SAFETY: Every caller passes a pointer to a live ObjTable.
    let count = unsafe { (*table).count };
    let new_count = count.checked_add(1).ok_or_else(TableError::oom)?;
    if capacity == 0 || (new_count as usize).saturating_mul(4) > capacity.saturating_mul(3) {
        let new_capacity = if capacity == 0 {
            4
        } else {
            capacity.checked_mul(2).ok_or_else(TableError::oom)?
        };
        rehash(table, alloc, new_capacity)?;
    }
    let (entries, mask) = entries_and_mask(table);
    let capacity = mask as usize + 1;
    insert_entry(entries, capacity, key, value, hash);
    // SAFETY: `table` points to a live ObjTable.
    unsafe {
        let table = &mut *table;
        table.count = new_count;
        if bump_version {
            table.version = table.version.wrapping_add(1);
        }
    }
    Ok(())
}

pub(super) fn remove_slot(
    table: *mut ObjTable,
    slot: usize,
    bump_version: bool,
) -> Result<(), TableError> {
    let (entries, mask) = entries_and_mask(table);
    if entries.is_null() || slot > mask as usize {
        return Err(TableError::runtime("Invalid table slot"));
    }
    let mask = mask as usize;
    let mut hole = slot;
    loop {
        let next = (hole + 1) & mask;
        // SAFETY: `next < capacity`, and `entries` owns `capacity`
        // initialized MapEntry slots.
        let next_entry = unsafe { *entries.add(next) };
        if next_entry.key.is_nil() || next_entry.psl == 0 {
            // SAFETY: `hole < capacity` and `entries` owns `capacity`
            // initialized MapEntry slots.
            unsafe { entries.add(hole).write(MapEntry::EMPTY) };
            break;
        }
        // SAFETY: `hole < capacity` and `entries` owns `capacity`
        // initialized MapEntry slots.
        unsafe {
            entries.add(hole).write(MapEntry {
                key: next_entry.key,
                value: next_entry.value,
                hash: next_entry.hash,
                psl: next_entry.psl - 1,
                flags: next_entry.flags,
            });
        }
        hole = next;
    }
    // SAFETY: `table` points to a live ObjTable with at least one entry.
    unsafe {
        let table = &mut *table;
        table.count = table.count.saturating_sub(1);
        if bump_version {
            table.version = table.version.wrapping_add(1);
        }
    }
    Ok(())
}

pub(super) fn entries(table: *mut ObjTable) -> Vec<(Value, Value)> {
    let (entries, mask) = entries_and_mask(table);
    let mut result = Vec::new();
    if entries.is_null() {
        return result;
    }
    let capacity = mask as usize + 1;
    for slot in 0..capacity {
        // SAFETY: `slot < capacity`, and `entries` owns `capacity`
        // initialized MapEntry slots.
        let entry = unsafe { &*entries.add(slot) };
        if !entry.key.is_nil() {
            result.push((entry.key, entry.value));
        }
    }
    result
}
