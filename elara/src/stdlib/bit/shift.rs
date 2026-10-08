use crate::value::Value;

use super::{BitContext, BitError, BitModule};

impl BitModule {
    fn shift_binary(
        &self,
        function: &str,
        context: &mut BitContext<'_>,
        args: &[Value],
        operation: impl FnOnce(i64, i64) -> i64,
    ) -> Result<Value, BitError> {
        Self::check_arity(function, args, 2)?;
        let value = Self::int_argument(function, args[0])?;
        let count = Self::int_argument(function, args[1])?;
        context.int_value(operation(value, count))
    }

    pub fn shl(&self, context: &mut BitContext<'_>, args: &[Value]) -> Result<Value, BitError> {
        self.shift_binary("shl", context, args, |value, count| {
            value.wrapping_shl((count as u32) & 63)
        })
    }

    pub fn shr(&self, context: &mut BitContext<'_>, args: &[Value]) -> Result<Value, BitError> {
        self.shift_binary("shr", context, args, |value, count| {
            value.wrapping_shr((count as u32) & 63)
        })
    }

    pub fn ushr(&self, context: &mut BitContext<'_>, args: &[Value]) -> Result<Value, BitError> {
        self.shift_binary("ushr", context, args, |value, count| {
            ((value as u64) >> ((count as u32) & 63)) as i64
        })
    }

    pub fn rol(&self, context: &mut BitContext<'_>, args: &[Value]) -> Result<Value, BitError> {
        self.shift_binary("rol", context, args, |value, count| {
            (value as u64).rotate_left((count as u32) & 63) as i64
        })
    }

    pub fn ror(&self, context: &mut BitContext<'_>, args: &[Value]) -> Result<Value, BitError> {
        self.shift_binary("ror", context, args, |value, count| {
            (value as u64).rotate_right((count as u32) & 63) as i64
        })
    }

    pub fn swap_bytes(
        &self,
        context: &mut BitContext<'_>,
        args: &[Value],
    ) -> Result<Value, BitError> {
        Self::check_arity("swap_bytes", args, 1)?;
        let value = Self::int_argument("swap_bytes", args[0])?;
        context.int_value(value.swap_bytes())
    }
}
