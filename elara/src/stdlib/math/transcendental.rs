use crate::value::Value;

use super::{MathError, MathModule};

impl MathModule {
    pub fn sqrt(&self, args: &[Value]) -> Result<Value, MathError> {
        self.unary_float(args, "sqrt", f64::sqrt)
    }

    pub fn sin(&self, args: &[Value]) -> Result<Value, MathError> {
        self.unary_float(args, "sin", f64::sin)
    }

    pub fn cos(&self, args: &[Value]) -> Result<Value, MathError> {
        self.unary_float(args, "cos", f64::cos)
    }

    pub fn tan(&self, args: &[Value]) -> Result<Value, MathError> {
        self.unary_float(args, "tan", f64::tan)
    }

    pub fn asin(&self, args: &[Value]) -> Result<Value, MathError> {
        self.unary_float(args, "asin", f64::asin)
    }

    pub fn acos(&self, args: &[Value]) -> Result<Value, MathError> {
        self.unary_float(args, "acos", f64::acos)
    }

    pub fn atan(&self, args: &[Value]) -> Result<Value, MathError> {
        self.unary_float(args, "atan", f64::atan)
    }

    pub fn exp(&self, args: &[Value]) -> Result<Value, MathError> {
        self.unary_float(args, "exp", f64::exp)
    }

    pub fn log2(&self, args: &[Value]) -> Result<Value, MathError> {
        self.unary_float(args, "log2", f64::log2)
    }

    pub fn log10(&self, args: &[Value]) -> Result<Value, MathError> {
        self.unary_float(args, "log10", f64::log10)
    }

    pub fn atan2(&self, args: &[Value]) -> Result<Value, MathError> {
        Self::check_arity("atan2", args, 2)?;
        let y = Self::number_argument("atan2", args[0])?;
        let x = Self::number_argument("atan2", args[1])?;
        Ok(Value::from_f64(numeric_f64(y).atan2(numeric_f64(x))))
    }

    pub fn log(&self, args: &[Value]) -> Result<Value, MathError> {
        Self::check_arity_range("log", args, 1, 2)?;
        let value = Self::number_argument("log", args[0])?;
        let natural = numeric_f64(value).ln();
        if let Some(base) = args.get(1) {
            let base = Self::number_argument("log", *base)?;
            return Ok(Value::from_f64(natural / numeric_f64(base).ln()));
        }
        Ok(Value::from_f64(natural))
    }

    fn unary_float(
        &self,
        args: &[Value],
        function: &str,
        operation: fn(f64) -> f64,
    ) -> Result<Value, MathError> {
        Self::check_arity(function, args, 1)?;
        let value = Self::number_argument(function, args[0])?;
        Ok(Value::from_f64(operation(numeric_f64(value))))
    }
}

fn numeric_f64(value: Value) -> f64 {
    if value.is_int() {
        value.to_i64().unwrap_or(0) as f64
    } else {
        value.as_f64()
    }
}
