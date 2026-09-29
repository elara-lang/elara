use crate::value::Value;

use super::{MathError, MathModule};

impl MathModule {
    pub fn is_nan(&self, args: &[Value]) -> Result<Value, MathError> {
        Self::check_arity("is_nan", args, 1)?;
        let value = Self::number_argument("is_nan", args[0])?;
        Ok(Value::from_bool(
            value.is_float() && value.as_f64().is_nan(),
        ))
    }

    pub fn is_inf(&self, args: &[Value]) -> Result<Value, MathError> {
        Self::check_arity("is_inf", args, 1)?;
        let value = Self::number_argument("is_inf", args[0])?;
        Ok(Value::from_bool(
            value.is_float() && value.as_f64().is_infinite(),
        ))
    }

    pub fn is_finite(&self, args: &[Value]) -> Result<Value, MathError> {
        Self::check_arity("is_finite", args, 1)?;
        let value = Self::number_argument("is_finite", args[0])?;
        let finite = if value.is_int() {
            true
        } else {
            value.as_f64().is_finite()
        };
        Ok(Value::from_bool(finite))
    }
}
