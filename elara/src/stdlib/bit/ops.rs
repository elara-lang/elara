use crate::value::Value;

use super::{BitContext, BitError, BitModule};

impl BitModule {
    fn binary(
        &self,
        function: &str,
        context: &mut BitContext<'_>,
        args: &[Value],
        operation: impl FnOnce(i64, i64) -> i64,
    ) -> Result<Value, BitError> {
        Self::check_arity(function, args, 2)?;
        let left = Self::int_argument(function, args[0])?;
        let right = Self::int_argument(function, args[1])?;
        context.int_value(operation(left, right))
    }

    pub fn band(&self, context: &mut BitContext<'_>, args: &[Value]) -> Result<Value, BitError> {
        self.binary("band", context, args, |left, right| left & right)
    }

    pub fn bor(&self, context: &mut BitContext<'_>, args: &[Value]) -> Result<Value, BitError> {
        self.binary("bor", context, args, |left, right| left | right)
    }

    pub fn bxor(&self, context: &mut BitContext<'_>, args: &[Value]) -> Result<Value, BitError> {
        self.binary("bxor", context, args, |left, right| left ^ right)
    }

    pub fn bnot(&self, context: &mut BitContext<'_>, args: &[Value]) -> Result<Value, BitError> {
        Self::check_arity("bnot", args, 1)?;
        let value = Self::int_argument("bnot", args[0])?;
        context.int_value(!value)
    }
}
