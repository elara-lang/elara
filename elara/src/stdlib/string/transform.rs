use crate::value::Value;

use super::{StringContext, StringError, StringModule};

impl StringModule {
    pub fn replace(
        &self,
        context: &mut StringContext<'_>,
        args: &[Value],
    ) -> Result<Value, StringError> {
        Self::check_arity("replace", args, 3)?;
        let string = Self::string_argument("replace", args[0])?;
        let target = Self::string_argument("replace", args[1])?;
        let replacement = Self::string_argument("replace", args[2])?;
        let target = Self::string_bytes(target);
        if target.is_empty() {
            return Ok(string);
        }
        let bytes = Self::string_bytes(string);
        let replacement = Self::string_bytes(replacement);
        let mut result = Vec::with_capacity(bytes.len());
        let mut index = 0usize;
        while index < bytes.len() {
            if index + target.len() <= bytes.len() && &bytes[index..index + target.len()] == target
            {
                result.extend_from_slice(replacement);
                index += target.len();
            } else {
                result.push(bytes[index]);
                index += 1;
            }
        }
        context.new_string(&result)
    }

    pub fn upper(
        &self,
        context: &mut StringContext<'_>,
        args: &[Value],
    ) -> Result<Value, StringError> {
        self.map_ascii(context, args, "upper", u8::to_ascii_uppercase)
    }

    pub fn lower(
        &self,
        context: &mut StringContext<'_>,
        args: &[Value],
    ) -> Result<Value, StringError> {
        self.map_ascii(context, args, "lower", u8::to_ascii_lowercase)
    }

    pub fn trim(
        &self,
        context: &mut StringContext<'_>,
        args: &[Value],
    ) -> Result<Value, StringError> {
        self.trim_bytes(context, args, "trim", true, true)
    }

    pub fn trim_start(
        &self,
        context: &mut StringContext<'_>,
        args: &[Value],
    ) -> Result<Value, StringError> {
        self.trim_bytes(context, args, "trim_start", true, false)
    }

    pub fn trim_end(
        &self,
        context: &mut StringContext<'_>,
        args: &[Value],
    ) -> Result<Value, StringError> {
        self.trim_bytes(context, args, "trim_end", false, true)
    }

    pub fn starts_with(&self, args: &[Value]) -> Result<Value, StringError> {
        Self::check_arity("starts_with", args, 2)?;
        let string = Self::string_argument("starts_with", args[0])?;
        let prefix = Self::string_argument("starts_with", args[1])?;
        Ok(Value::from_bool(
            Self::string_bytes(string).starts_with(Self::string_bytes(prefix)),
        ))
    }

    pub fn ends_with(&self, args: &[Value]) -> Result<Value, StringError> {
        Self::check_arity("ends_with", args, 2)?;
        let string = Self::string_argument("ends_with", args[0])?;
        let suffix = Self::string_argument("ends_with", args[1])?;
        Ok(Value::from_bool(
            Self::string_bytes(string).ends_with(Self::string_bytes(suffix)),
        ))
    }

    fn map_ascii(
        &self,
        context: &mut StringContext<'_>,
        args: &[Value],
        function: &str,
        map: fn(&u8) -> u8,
    ) -> Result<Value, StringError> {
        Self::check_arity(function, args, 1)?;
        let string = Self::string_argument(function, args[0])?;
        let bytes = Self::string_bytes(string);
        let mut result = Vec::with_capacity(bytes.len());
        for byte in bytes {
            result.push(map(byte));
        }
        context.new_string(&result)
    }

    fn trim_bytes(
        &self,
        context: &mut StringContext<'_>,
        args: &[Value],
        function: &str,
        trim_start: bool,
        trim_end: bool,
    ) -> Result<Value, StringError> {
        Self::check_arity(function, args, 1)?;
        let string = Self::string_argument(function, args[0])?;
        let bytes = Self::string_bytes(string);
        let mut start = 0usize;
        let mut end = bytes.len();
        if trim_start {
            while start < end && is_ascii_trim_whitespace(bytes[start]) {
                start += 1;
            }
        }
        if trim_end {
            while end > start && is_ascii_trim_whitespace(bytes[end - 1]) {
                end -= 1;
            }
        }
        context.new_string(&bytes[start..end])
    }
}

fn is_ascii_trim_whitespace(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C)
}
