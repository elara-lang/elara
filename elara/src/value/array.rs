use core::fmt;
use core::mem::size_of;

use crate::gc::{GcAllocator, gc_barrier_back_val};
use crate::status::ElaraStatus;
use crate::types::value_type_name;

use super::{ARRAY_FLAG_FROZEN, GcHeader, ObjArray, ObjType, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArrayError {
    pub status: ElaraStatus,
    pub message: String,
}

impl ArrayError {
    fn runtime(message: impl Into<String>) -> Self {
        Self {
            status: ElaraStatus::ErrRuntime,
            message: message.into(),
        }
    }

    fn oom() -> Self {
        Self {
            status: ElaraStatus::ErrOom,
            message: "Out of memory".to_string(),
        }
    }
}

impl fmt::Display for ArrayError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ArrayError {}

fn as_array(value: Value) -> Result<*mut ObjArray, ArrayError> {
    if !value.is_obj_type(ObjType::Array) {
        return Err(ArrayError::runtime(format!(
            "Attempt to index {}",
            value_type_name(value)
        )));
    }
    Ok(value.as_obj().cast::<ObjArray>())
}

fn index_value(index: Value) -> Result<i64, ArrayError> {
    if !index.is_int() {
        return Err(ArrayError::runtime(format!(
            "Array index must be an int, got {}",
            value_type_name(index)
        )));
    }
    index
        .to_i64()
        .ok_or_else(|| ArrayError::runtime("Array index must be an int, got int"))
}

fn normalize_index(len: i64, index: i64) -> i64 {
    if index < 0 {
        len.saturating_add(index)
    } else {
        index
    }
}

pub fn array_from_values(
    values: &[Value],
    alloc: &mut GcAllocator,
    all_objects: &mut *mut GcHeader,
    gc_color: u8,
) -> Result<Value, ArrayError> {
    let Some(array) = ObjArray::from_values(alloc, all_objects, gc_color, values) else {
        return Err(ArrayError::oom());
    };
    Ok(Value::from_obj(array.cast::<GcHeader>(), ObjType::Array))
}

pub fn array_get(array: Value, index: Value) -> Result<Value, ArrayError> {
    let pointer = as_array(array)?;
    let index = index_value(index)?;
    // SAFETY: The value tag was verified as ObjType::Array, so it points to a
    // live ObjArray with initialized length and storage fields.
    let (data, len) = unsafe {
        let array = &*pointer;
        (array.data, i64::from(array.len))
    };
    let normalized = normalize_index(len, index);
    if normalized < 0 || normalized >= len || data.is_null() {
        return Ok(Value::NIL);
    }
    // SAFETY: `normalized < len` and `data` owns at least `len` initialized
    // Value slots.
    Ok(unsafe { *data.add(normalized as usize) })
}

pub fn array_freeze(value: Value) -> Result<Value, ArrayError> {
    let pointer = as_array(value)?;
    // SAFETY: The value tag was verified as ObjType::Array.
    unsafe {
        (*pointer).reserved |= ARRAY_FLAG_FROZEN;
    }
    Ok(value)
}

pub fn array_is_frozen(value: Value) -> Result<bool, ArrayError> {
    let pointer = as_array(value)?;
    // SAFETY: The value tag was verified as ObjType::Array.
    Ok(unsafe { (*pointer).reserved & ARRAY_FLAG_FROZEN != 0 })
}

pub fn array_write_index(array: Value, index: Value) -> Result<i64, ArrayError> {
    let pointer = as_array(array)?;
    // SAFETY: The value tag was verified as ObjType::Array.
    if unsafe { (*pointer).reserved & ARRAY_FLAG_FROZEN != 0 } {
        return Err(ArrayError::runtime("Cannot modify frozen table"));
    }
    let index = index_value(index)?;
    // SAFETY: The value tag was verified as ObjType::Array, so it points to a
    // live ObjArray with an initialized length.
    let len = unsafe { i64::from((*pointer).len) };
    let normalized = normalize_index(len, index);
    if normalized < 0 || normalized > len {
        return Err(ArrayError::runtime("Array index out of bounds"));
    }
    Ok(normalized)
}

pub fn array_set(
    array: Value,
    index: Value,
    value: Value,
    alloc: &mut GcAllocator,
) -> Result<(), ArrayError> {
    let pointer = as_array(array)?;
    let normalized = array_write_index(array, index)?;
    // SAFETY: The value tag was verified as ObjType::Array, so it points to a
    // live ObjArray with initialized length, capacity, version, and storage.
    let (len, capacity, data) = unsafe {
        let array = &*pointer;
        (array.len, array.capacity, array.data)
    };
    let slot = normalized as usize;
    if slot < len as usize {
        if data.is_null() {
            return Err(ArrayError::runtime("Array index out of bounds"));
        }
        // SAFETY: `slot < len` and `data` owns at least `len` initialized
        // Value slots.
        unsafe {
            *data.add(slot) = value;
            gc_barrier_back_val(pointer.cast::<GcHeader>(), value);
        }
        return Ok(());
    }

    let new_len = len.checked_add(1).ok_or_else(ArrayError::oom)?;
    let mut new_data = data;
    let mut new_capacity = capacity;
    if len == capacity {
        let grown = if capacity == 0 {
            4
        } else {
            capacity.checked_mul(2).ok_or_else(ArrayError::oom)?
        };
        let old_bytes = (capacity as usize)
            .checked_mul(size_of::<Value>())
            .ok_or_else(ArrayError::oom)?;
        let new_bytes = (grown as usize)
            .checked_mul(size_of::<Value>())
            .ok_or_else(ArrayError::oom)?;
        // SAFETY: `data` is null when `capacity` is zero, otherwise it was
        // allocated by `alloc` with `old_bytes`.
        let Some(raw) = (unsafe { alloc.realloc_bytes(data.cast::<u8>(), old_bytes, new_bytes) })
        else {
            return Err(ArrayError::oom());
        };
        new_data = raw.as_ptr().cast::<Value>();
        for offset in capacity..grown {
            // SAFETY: `offset < grown` and `new_data` owns `grown` Value slots.
            unsafe { new_data.add(offset as usize).write(Value::NIL) };
        }
        new_capacity = grown;
    }
    if new_data.is_null() {
        return Err(ArrayError::oom());
    }
    // SAFETY: `new_data` has at least `len + 1` slots after the growth check,
    // and `pointer` refers to the live ObjArray being updated.
    unsafe {
        new_data.add(len as usize).write(value);
        let array = &mut *pointer;
        array.data = new_data;
        array.capacity = new_capacity;
        array.len = new_len;
        array.version = array.version.wrapping_add(1);
        gc_barrier_back_val(pointer.cast::<GcHeader>(), value);
    }
    Ok(())
}

pub fn array_len(value: Value) -> Result<Value, ArrayError> {
    if !value.is_obj_type(ObjType::Array) {
        return Err(ArrayError::runtime(format!(
            "Attempt to get length of {}",
            value_type_name(value)
        )));
    }
    let pointer = value.as_obj().cast::<ObjArray>();
    // SAFETY: The value tag was verified as ObjType::Array, so it points to a
    // live ObjArray with an initialized length.
    let len = unsafe { (*pointer).len };
    Ok(Value::from_i48(i64::from(len)))
}

pub fn array_contains(array: Value, needle: Value) -> Result<bool, ArrayError> {
    if !array.is_obj_type(ObjType::Array) {
        return Err(ArrayError::runtime(format!(
            "Attempt to use 'in' with {} and {}",
            value_type_name(needle),
            value_type_name(array)
        )));
    }
    let pointer = array.as_obj().cast::<ObjArray>();
    // SAFETY: The value tag was verified as ObjType::Array, so it points to a
    // live ObjArray with initialized length and storage fields.
    let (data, len) = unsafe {
        let array = &*pointer;
        (array.data, array.len as usize)
    };
    if data.is_null() {
        return Ok(false);
    }
    for index in 0..len {
        // SAFETY: `index < len` and `data` owns at least `len` initialized
        // Value slots.
        let element = unsafe { *data.add(index) };
        if element.val_equal(needle) {
            return Ok(true);
        }
    }
    Ok(false)
}
