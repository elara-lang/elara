use crate::value::Value;

use super::{BitContext, BitError, BitModule};

impl BitModule {
    fn count_unary(
        &self,
        function: &str,
        context: &mut BitContext<'_>,
        args: &[Value],
        operation: impl FnOnce(i64) -> u32,
    ) -> Result<Value, BitError> {
        Self::check_arity(function, args, 1)?;
        let value = Self::int_argument(function, args[0])?;
        context.int_value(i64::from(operation(value)))
    }

    pub fn count_ones(
        &self,
        context: &mut BitContext<'_>,
        args: &[Value],
    ) -> Result<Value, BitError> {
        self.count_unary("count_ones", context, args, |value| value.count_ones())
    }

    pub fn leading_zeros(
        &self,
        context: &mut BitContext<'_>,
        args: &[Value],
    ) -> Result<Value, BitError> {
        self.count_unary("leading_zeros", context, args, |value| {
            value.leading_zeros()
        })
    }

    pub fn trailing_zeros(
        &self,
        context: &mut BitContext<'_>,
        args: &[Value],
    ) -> Result<Value, BitError> {
        self.count_unary("trailing_zeros", context, args, |value| {
            value.trailing_zeros()
        })
    }
}
