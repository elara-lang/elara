use crate::value::Value;

use super::{StringError, StringModule};

impl StringModule {
    pub fn is_utf8(&self, args: &[Value]) -> Result<Value, StringError> {
        Self::check_arity("is_utf8", args, 1)?;
        let string = Self::string_argument("is_utf8", args[0])?;
        Ok(Value::from_bool(
            utf8_scalar_count(Self::string_bytes(string)).is_some(),
        ))
    }

    pub fn utf8_len(&self, args: &[Value]) -> Result<Value, StringError> {
        Self::check_arity("utf8_len", args, 1)?;
        let string = Self::string_argument("utf8_len", args[0])?;
        match utf8_scalar_count(Self::string_bytes(string)) {
            Some(count) => Ok(Value::from_i48(count as i64)),
            None => Ok(Value::NIL),
        }
    }
}

fn utf8_scalar_count(bytes: &[u8]) -> Option<usize> {
    let mut count = 0usize;
    let mut index = 0usize;
    while index < bytes.len() {
        let lead = bytes[index];
        if lead <= 0x7F {
            index += 1;
            count += 1;
            continue;
        }
        let width = match lead {
            0xC2..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF4 => 4,
            _ => return None,
        };
        if index + width > bytes.len() {
            return None;
        }
        match lead {
            0xE0 => {
                if !(0xA0..=0xBF).contains(&bytes[index + 1]) {
                    return None;
                }
            }
            0xED => {
                if !(0x80..=0x9F).contains(&bytes[index + 1]) {
                    return None;
                }
            }
            0xF0 => {
                if !(0x90..=0xBF).contains(&bytes[index + 1]) {
                    return None;
                }
            }
            0xF4 => {
                if !(0x80..=0x8F).contains(&bytes[index + 1]) {
                    return None;
                }
            }
            _ => {
                if !(0x80..=0xBF).contains(&bytes[index + 1]) {
                    return None;
                }
            }
        }
        for offset in 2..width {
            if !(0x80..=0xBF).contains(&bytes[index + offset]) {
                return None;
            }
        }
        index += width;
        count += 1;
    }
    Some(count)
}
