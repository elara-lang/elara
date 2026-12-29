use crate::value::{ObjType, Value};

use super::{StringContext, StringError, StringModule};

impl StringModule {
    pub fn len(&self, args: &[Value]) -> Result<Value, StringError> {
        Self::check_arity("len", args, 1)?;
        let string = Self::string_argument("len", args[0])?;
        let bytes = Self::string_bytes(string);
        Ok(Value::from_i48(bytes.len() as i64))
    }

    pub fn index(
        &self,
        context: &mut StringContext<'_>,
        string: Value,
        index: Value,
    ) -> Result<Value, StringError> {
        if !string.is_obj_type(ObjType::String) {
            return Err(StringError::runtime(format!(
                "Attempt to index {}",
                crate::types::value_type_name(string)
            )));
        }
        if !index.is_int() {
            return Err(Self::index_error(index));
        }
        let position = index.to_i64().unwrap_or(0);
        let len = Self::string_bytes(string).len() as i64;
        let normalized = if position < 0 {
            len + position
        } else {
            position
        };
        if normalized < 0 || normalized >= len {
            return Ok(Value::NIL);
        }
        let byte = Self::string_bytes(string)[normalized as usize];
        context.new_string(&[byte])
    }

    pub fn set_index(
        &self,
        string: Value,
        _index: Value,
        _value: Value,
    ) -> Result<(), StringError> {
        if string.is_obj_type(ObjType::String) {
            Err(StringError::runtime("Cannot modify string"))
        } else {
            Err(StringError::runtime(format!(
                "Attempt to index {}",
                crate::types::value_type_name(string)
            )))
        }
    }

    pub fn byte(&self, args: &[Value]) -> Result<Value, StringError> {
        Self::check_arity_range("byte", args, 1, 2)?;
        let string = Self::string_argument("byte", args[0])?;
        let bytes = Self::string_bytes(string);
        let position = match args.get(1) {
            Some(index) => {
                if !index.is_int() {
                    return Err(StringError::runtime("string.byte expects an int"));
                }
                index.to_i64().unwrap_or(0)
            }
            None => 0,
        };
        let len = bytes.len() as i64;
        let normalized = if position < 0 {
            len + position
        } else {
            position
        };
        if normalized < 0 || normalized >= len {
            return Ok(Value::NIL);
        }
        Ok(Value::from_i48(i64::from(bytes[normalized as usize])))
    }

    pub fn char(
        &self,
        context: &mut StringContext<'_>,
        args: &[Value],
    ) -> Result<Value, StringError> {
        let mut bytes = Vec::with_capacity(args.len());
        for value in args {
            if !value.is_int() {
                return Err(StringError::runtime(
                    "string.char expects byte values 0..=255",
                ));
            }
            let byte = value.to_i64().unwrap_or(-1);
            if !(0..=255).contains(&byte) {
                return Err(StringError::runtime(
                    "string.char expects byte values 0..=255",
                ));
            }
            bytes.push(byte as u8);
        }
        context.new_string(&bytes)
    }
}
