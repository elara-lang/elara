use core::cmp::Ordering;

use crate::value::Value;

use super::{MathError, MathModule};

const TWO_POW_63: f64 = 9_223_372_036_854_775_808.0;

pub(super) fn compare_numbers(left: Value, right: Value) -> Option<Ordering> {
    if let (Some(left), Some(right)) = (left.to_i64(), right.to_i64()) {
        return Some(left.cmp(&right));
    }
    if left.is_int() && right.is_float() {
        return compare_int_float(left.to_i64()?, right.as_f64());
    }
    if left.is_float() && right.is_int() {
        return compare_int_float(right.to_i64()?, left.as_f64()).map(Ordering::reverse);
    }
    if left.is_float() && right.is_float() {
        return left.as_f64().partial_cmp(&right.as_f64());
    }
    None
}

fn compare_int_float(integer: i64, float: f64) -> Option<Ordering> {
    if float.is_nan() {
        return None;
    }
    if float == f64::INFINITY {
        return Some(Ordering::Less);
    }
    if float == f64::NEG_INFINITY {
        return Some(Ordering::Greater);
    }
    if float >= TWO_POW_63 {
        return Some(Ordering::Less);
    }
    if float < -TWO_POW_63 {
        return Some(Ordering::Greater);
    }
    let truncated = float.trunc() as i64;
    let ordering = integer.cmp(&truncated);
    if ordering != Ordering::Equal {
        return Some(ordering);
    }
    let fraction = float - truncated as f64;
    if fraction > 0.0 {
        Some(Ordering::Less)
    } else if fraction < 0.0 {
        Some(Ordering::Greater)
    } else {
        Some(Ordering::Equal)
    }
}

impl MathModule {
    pub fn min(&self, args: &[Value]) -> Result<Value, MathError> {
        self.extreme(args, "min", Ordering::Less)
    }

    pub fn max(&self, args: &[Value]) -> Result<Value, MathError> {
        self.extreme(args, "max", Ordering::Greater)
    }

    pub fn clamp(&self, args: &[Value]) -> Result<Value, MathError> {
        Self::check_arity("clamp", args, 3)?;
        let x = Self::number_argument("clamp", args[0])?;
        let lo = Self::number_argument("clamp", args[1])?;
        let hi = Self::number_argument("clamp", args[2])?;
        let ordered = matches!(
            compare_numbers(lo, hi),
            Some(Ordering::Less | Ordering::Equal)
        );
        if !ordered {
            return Err(MathError::runtime("math.clamp requires lo <= hi"));
        }
        if x.is_float() && x.as_f64().is_nan() {
            return Ok(x);
        }
        if matches!(compare_numbers(x, lo), Some(Ordering::Less)) {
            return Ok(lo);
        }
        if matches!(compare_numbers(x, hi), Some(Ordering::Greater)) {
            return Ok(hi);
        }
        Ok(x)
    }

    fn extreme(
        &self,
        args: &[Value],
        function: &str,
        choose: Ordering,
    ) -> Result<Value, MathError> {
        if args.is_empty() {
            return Err(MathError::runtime(format!(
                "math.{function} expects at least 1 argument"
            )));
        }
        for &argument in args {
            Self::number_argument(function, argument)?;
        }
        if args
            .iter()
            .any(|value| value.is_float() && value.as_f64().is_nan())
        {
            return Ok(Value::from_f64(f64::NAN));
        }
        let mut selected = args[0];
        for &argument in &args[1..] {
            if compare_numbers(argument, selected) == Some(choose) {
                selected = argument;
            }
        }
        Ok(selected)
    }
}
