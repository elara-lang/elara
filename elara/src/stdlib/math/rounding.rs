use crate::value::Value;

use super::{MathContext, MathError, MathModule};

impl MathModule {
    pub fn abs(&self, context: &mut MathContext<'_>, args: &[Value]) -> Result<Value, MathError> {
        Self::check_arity("abs", args, 1)?;
        let value = Self::number_argument("abs", args[0])?;
        if value.is_int() {
            let integer = value.to_i64().unwrap_or(0);
            if integer == i64::MIN {
                return Err(MathError::runtime("Integer overflow"));
            }
            return context.int_value(integer.abs());
        }
        Ok(Value::from_f64(value.as_f64().abs()))
    }

    pub fn floor(&self, context: &mut MathContext<'_>, args: &[Value]) -> Result<Value, MathError> {
        self.rounded_int(context, args, "floor", f64::floor)
    }

    pub fn ceil(&self, context: &mut MathContext<'_>, args: &[Value]) -> Result<Value, MathError> {
        self.rounded_int(context, args, "ceil", f64::ceil)
    }

    pub fn trunc(&self, context: &mut MathContext<'_>, args: &[Value]) -> Result<Value, MathError> {
        self.rounded_int(context, args, "trunc", f64::trunc)
    }

    pub fn round(&self, context: &mut MathContext<'_>, args: &[Value]) -> Result<Value, MathError> {
        self.rounded_int(context, args, "round", f64::round)
    }

    pub fn idiv(&self, context: &mut MathContext<'_>, args: &[Value]) -> Result<Value, MathError> {
        Self::check_arity("idiv", args, 2)?;
        if !args[0].is_int() || !args[1].is_int() {
            return Err(MathError::runtime("math.idiv expects int arguments"));
        }
        let left = args[0].to_i64().unwrap_or(0);
        let right = args[1].to_i64().unwrap_or(0);
        if right == 0 {
            return Err(MathError::runtime("Division by zero"));
        }
        if left == i64::MIN && right == -1 {
            return Err(MathError::runtime("Integer overflow"));
        }
        let quotient = left / right;
        let remainder = left % right;
        let result = if remainder != 0 && ((remainder > 0) != (right > 0)) {
            quotient - 1
        } else {
            quotient
        };
        context.int_value(result)
    }

    fn rounded_int(
        &self,
        context: &mut MathContext<'_>,
        args: &[Value],
        function: &str,
        round: fn(f64) -> f64,
    ) -> Result<Value, MathError> {
        Self::check_arity(function, args, 1)?;
        let value = Self::number_argument(function, args[0])?;
        if value.is_int() {
            return Ok(value);
        }
        let rounded = round(value.as_f64());
        if !rounded.is_finite()
            || !(-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&rounded)
        {
            return Err(MathError::runtime("Cannot convert float to int"));
        }
        context.int_value(rounded as i64)
    }
}
