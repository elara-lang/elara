use crate::value::Value;

use super::{StringContext, StringError, StringModule};

impl StringModule {
    pub fn slice(
        &self,
        context: &mut StringContext<'_>,
        args: &[Value],
    ) -> Result<Value, StringError> {
        Self::check_arity_range("slice", args, 2, 3)?;
        let string = Self::string_argument("slice", args[0])?;
        let bytes = Self::string_bytes(string);
        let len = bytes.len() as i64;
        let start_raw = Self::int_argument("slice", args[1])?;
        let end_raw = match args.get(2) {
            Some(end) => Self::int_argument("slice", *end)?,
            None => len,
        };
        let normalize = |index: i64| {
            let normalized = if index < 0 { len + index } else { index };
            normalized.clamp(0, len)
        };
        let start = normalize(start_raw);
        let end = normalize(end_raw);
        if start >= end {
            return context.new_string(&[]);
        }
        context.new_string(&bytes[start as usize..end as usize])
    }

    pub fn find(&self, args: &[Value]) -> Result<Value, StringError> {
        Self::check_arity_range("find", args, 2, 3)?;
        let string = Self::string_argument("find", args[0])?;
        let needle = Self::string_argument("find", args[1])?;
        let bytes = Self::string_bytes(string);
        let needle = Self::string_bytes(needle);
        let len = bytes.len() as i64;
        let start_raw = match args.get(2) {
            Some(start) => Self::int_argument("find", *start)?,
            None => 0,
        };
        let normalized = if start_raw < 0 {
            len + start_raw
        } else {
            start_raw
        };
        let start = normalized.clamp(0, len) as usize;
        if needle.is_empty() {
            return Ok(Value::from_i48(start as i64));
        }
        if needle.len() > bytes.len() - start {
            return Ok(Value::NIL);
        }
        match bytes[start..]
            .windows(needle.len())
            .position(|window| window == needle)
        {
            Some(offset) => Ok(Value::from_i48((start + offset) as i64)),
            None => Ok(Value::NIL),
        }
    }
}
