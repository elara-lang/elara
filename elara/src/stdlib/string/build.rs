use crate::value::Value;

use super::{StringContext, StringError, StringModule};

impl StringModule {
    pub fn split(
        &self,
        context: &mut StringContext<'_>,
        args: &[Value],
    ) -> Result<Value, StringError> {
        Self::check_arity("split", args, 2)?;
        let string = Self::string_argument("split", args[0])?;
        let separator = Self::string_argument("split", args[1])?;
        let bytes = Self::string_bytes(string);
        let separator = Self::string_bytes(separator);
        let mut parts: Vec<Vec<u8>> = Vec::new();
        if separator.is_empty() {
            if bytes.is_empty() {
                parts.push(Vec::new());
            } else {
                for byte in bytes {
                    parts.push(vec![*byte]);
                }
            }
        } else {
            let mut start = 0usize;
            let mut index = 0usize;
            while index + separator.len() <= bytes.len() {
                if &bytes[index..index + separator.len()] == separator {
                    parts.push(bytes[start..index].to_vec());
                    index += separator.len();
                    start = index;
                } else {
                    index += 1;
                }
            }
            parts.push(bytes[start..].to_vec());
        }
        let mut values = Vec::with_capacity(parts.len());
        for part in parts {
            values.push(context.new_string(&part)?);
        }
        context.new_array(&values)
    }

    pub fn rep(
        &self,
        context: &mut StringContext<'_>,
        args: &[Value],
    ) -> Result<Value, StringError> {
        Self::check_arity_range("rep", args, 2, 3)?;
        let string = Self::string_argument("rep", args[0])?;
        let count = Self::int_argument("rep", args[1])?;
        let separator = match args.get(2) {
            Some(separator) => Self::string_argument("rep", *separator)?,
            None => Value::NIL,
        };
        if count <= 0 {
            return context.new_string(&[]);
        }
        let repeat = count as usize;
        let bytes = Self::string_bytes(string);
        let separator = if separator.is_nil() {
            &[][..]
        } else {
            Self::string_bytes(separator)
        };
        let separator_total = separator
            .len()
            .checked_mul(repeat - 1)
            .ok_or_else(StringError::oom)?;
        let text_total = bytes
            .len()
            .checked_mul(repeat)
            .ok_or_else(StringError::oom)?;
        let total = text_total
            .checked_add(separator_total)
            .ok_or_else(StringError::oom)?;
        let mut result = Vec::new();
        result
            .try_reserve_exact(total)
            .map_err(|_| StringError::oom())?;
        for index in 0..repeat {
            if index > 0 && !separator.is_empty() {
                result.extend_from_slice(separator);
            }
            result.extend_from_slice(bytes);
        }
        context.new_string(&result)
    }
}
