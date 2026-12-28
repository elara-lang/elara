use core::fmt;

use crate::status::ElaraStatus;
use crate::types::value_type_name;
use crate::value::{ObjArray, ObjString, ObjTable, ObjType, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IterableError {
    pub status: ElaraStatus,
    pub message: String,
}

impl IterableError {
    fn runtime(message: impl Into<String>) -> Self {
        Self {
            status: ElaraStatus::ErrRuntime,
            message: message.into(),
        }
    }
}

impl fmt::Display for IterableError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for IterableError {}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum IterableValue {
    Value(Value),
    Int(i64),
    Byte(u8),
}

impl IterableValue {
    #[must_use]
    pub const fn as_value(self) -> Option<Value> {
        match self {
            Self::Value(value) => Some(value),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_i64(self) -> Option<i64> {
        match self {
            Self::Int(value) => Some(value),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_byte(self) -> Option<u8> {
        match self {
            Self::Byte(value) => Some(value),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct IterableItem {
    pub key: Option<IterableValue>,
    pub value: IterableValue,
}

#[derive(Debug, Clone)]
enum IterableState {
    Array {
        array: *mut ObjArray,
        version: u32,
        index: usize,
        len: usize,
        with_key: bool,
    },
    Table {
        table: *mut ObjTable,
        version: u32,
        index: usize,
        capacity: usize,
        with_key: bool,
    },
    String {
        string: *mut ObjString,
        index: usize,
        len: usize,
        with_key: bool,
    },
}

#[derive(Debug, Clone)]
pub struct IterableIterator {
    state: IterableState,
}

impl IterableIterator {
    pub fn new(iterable: Value, with_key: bool) -> Result<Self, IterableError> {
        if iterable.is_obj_type(ObjType::Array) {
            let array = iterable.as_obj().cast::<ObjArray>();
            // SAFETY: The value tag was verified as ObjType::Array, so it
            // points to a live ObjArray.
            let (version, len) = unsafe {
                let array = &*array;
                (array.version, array.len as usize)
            };
            Ok(Self {
                state: IterableState::Array {
                    array,
                    version,
                    index: 0,
                    len,
                    with_key,
                },
            })
        } else if iterable.is_obj_type(ObjType::Table) {
            let table = iterable.as_obj().cast::<ObjTable>();
            // SAFETY: The value tag was verified as ObjType::Table, so it
            // points to a live ObjTable.
            let (version, capacity) = unsafe {
                let table = &*table;
                let capacity = if table.entries.is_null() {
                    0
                } else {
                    table.mask as usize + 1
                };
                (table.version, capacity)
            };
            Ok(Self {
                state: IterableState::Table {
                    table,
                    version,
                    index: 0,
                    capacity,
                    with_key,
                },
            })
        } else if iterable.is_obj_type(ObjType::String) {
            let string = iterable.as_obj().cast::<ObjString>();
            // SAFETY: The value tag was verified as ObjType::String, so it
            // points to a live ObjString.
            let len = unsafe { (*string).byte_len as usize };
            Ok(Self {
                state: IterableState::String {
                    string,
                    index: 0,
                    len,
                    with_key,
                },
            })
        } else {
            Err(IterableError::runtime(format!(
                "Cannot iterate over {}",
                value_type_name(iterable)
            )))
        }
    }

    pub fn next_item(&mut self) -> Result<Option<IterableItem>, IterableError> {
        match &mut self.state {
            IterableState::Array {
                array,
                version,
                index,
                len,
                with_key,
            } => {
                // SAFETY: The iterator was constructed from an ObjType::Array
                // value whose object remains live for the iteration.
                let (current_version, data) = unsafe {
                    let array = &**array;
                    (array.version, array.data)
                };
                if current_version != *version {
                    return Err(IterableError::runtime("Array modified during iteration"));
                }
                if *index >= *len {
                    return Ok(None);
                }
                let value = if data.is_null() {
                    Value::NIL
                } else {
                    // SAFETY: `index < len` and `data` owns at least `len`
                    // initialized Value slots.
                    unsafe { *data.add(*index) }
                };
                let slot = *index;
                *index += 1;
                let key = if *with_key {
                    Some(IterableValue::Int(slot as i64))
                } else {
                    None
                };
                Ok(Some(IterableItem {
                    key,
                    value: IterableValue::Value(value),
                }))
            }
            IterableState::Table {
                table,
                version,
                index,
                capacity,
                with_key,
            } => {
                // SAFETY: The iterator was constructed from an ObjType::Table
                // value whose object remains live for the iteration.
                let (current_version, entries) = unsafe {
                    let table = &**table;
                    (table.version, table.entries)
                };
                if current_version != *version {
                    return Err(IterableError::runtime("Table modified during iteration"));
                }
                while *index < *capacity {
                    let slot = *index;
                    *index += 1;
                    // SAFETY: `slot < capacity` and `entries` is non-null
                    // with `capacity` MapEntry slots.
                    let entry = unsafe { &*entries.add(slot) };
                    if entry.key.is_nil() {
                        continue;
                    }
                    let key = if *with_key {
                        Some(IterableValue::Value(entry.key))
                    } else {
                        None
                    };
                    return Ok(Some(IterableItem {
                        key,
                        value: IterableValue::Value(entry.value),
                    }));
                }
                Ok(None)
            }
            IterableState::String {
                string,
                index,
                len,
                with_key,
            } => {
                if *index >= *len {
                    return Ok(None);
                }
                let slot = *index;
                // SAFETY: The iterator was constructed from an ObjType::String
                // value whose immutable bytes remain live for the iteration.
                let byte = unsafe {
                    let bytes = (&**string).as_bytes();
                    *bytes.get_unchecked(slot)
                };
                *index += 1;
                let key = if *with_key {
                    Some(IterableValue::Int(slot as i64))
                } else {
                    None
                };
                Ok(Some(IterableItem {
                    key,
                    value: IterableValue::Byte(byte),
                }))
            }
        }
    }

    pub fn collect_items(mut self) -> Result<Vec<IterableItem>, IterableError> {
        let mut items = Vec::new();
        while let Some(item) = self.next_item()? {
            items.push(item);
        }
        Ok(items)
    }
}
