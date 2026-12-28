use core::fmt;

use crate::status::ElaraStatus;
use crate::types::value_type_name;
use crate::value::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RangeError {
    pub status: ElaraStatus,
    pub message: String,
}

impl RangeError {
    fn runtime(message: impl Into<String>) -> Self {
        Self {
            status: ElaraStatus::ErrRuntime,
            message: message.into(),
        }
    }
}

impl fmt::Display for RangeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for RangeError {}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RangeNumber {
    Int(i64),
    Float(f64),
}

impl RangeNumber {
    #[must_use]
    pub const fn as_i64(self) -> Option<i64> {
        match self {
            Self::Int(value) => Some(value),
            Self::Float(_) => None,
        }
    }

    #[must_use]
    pub const fn as_f64(self) -> Option<f64> {
        match self {
            Self::Int(_) => None,
            Self::Float(value) => Some(value),
        }
    }

    #[must_use]
    pub const fn is_float(self) -> bool {
        matches!(self, Self::Float(_))
    }

    #[must_use]
    pub fn to_value(self) -> Option<Value> {
        match self {
            Self::Int(value) if Value::fits_i48(value) => Some(Value::from_i48(value)),
            Self::Float(value) => Some(Value::from_f64(value)),
            Self::Int(_) => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum RangeIterator {
    Int {
        current: i64,
        end: i64,
        step: i64,
        inclusive: bool,
    },
    Float {
        current: f64,
        end: f64,
        step: f64,
        inclusive: bool,
    },
}

impl RangeIterator {
    pub fn new(
        start: Value,
        end: Value,
        step: Option<Value>,
        inclusive: bool,
    ) -> Result<Self, RangeError> {
        validate_number(start)?;
        validate_number(end)?;
        if let Some(step) = step {
            validate_number(step)?;
        }
        let start_float = start.is_float();
        let end_float = end.is_float();
        let step_float = step.is_some_and(|value| value.is_float());
        let float_mode = start_float || end_float || step_float;

        if float_mode {
            let start = number_as_f64(start).ok_or_else(|| bound_error(start))?;
            let end = number_as_f64(end).ok_or_else(|| bound_error(end))?;
            let step = match step {
                Some(value) => number_as_f64(value).ok_or_else(|| bound_error(value))?,
                None => 1.0,
            };
            if step == 0.0 {
                return Err(RangeError::runtime("Range step cannot be zero"));
            }
            Ok(Self::Float {
                current: start,
                end,
                step,
                inclusive,
            })
        } else {
            let start = start.to_i64().ok_or_else(|| bound_error(start))?;
            let end = end.to_i64().ok_or_else(|| bound_error(end))?;
            let step = match step {
                Some(value) => value.to_i64().ok_or_else(|| bound_error(value))?,
                None => 1,
            };
            if step == 0 {
                return Err(RangeError::runtime("Range step cannot be zero"));
            }
            Ok(Self::Int {
                current: start,
                end,
                step,
                inclusive,
            })
        }
    }

    #[must_use]
    pub const fn is_float(&self) -> bool {
        matches!(self, Self::Float { .. })
    }
}

impl Iterator for RangeIterator {
    type Item = RangeNumber;

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Int {
                current,
                end,
                step,
                inclusive,
            } => {
                let within = if *step > 0 {
                    if *inclusive {
                        *current <= *end
                    } else {
                        *current < *end
                    }
                } else if *inclusive {
                    *current >= *end
                } else {
                    *current > *end
                };
                if !within {
                    return None;
                }
                let value = *current;
                *current = current.wrapping_add(*step);
                Some(RangeNumber::Int(value))
            }
            Self::Float {
                current,
                end,
                step,
                inclusive,
            } => {
                let within = if *step > 0.0 {
                    if *inclusive {
                        *current <= *end
                    } else {
                        *current < *end
                    }
                } else if *inclusive {
                    *current >= *end
                } else {
                    *current > *end
                };
                if !within {
                    return None;
                }
                let value = *current;
                *current += *step;
                Some(RangeNumber::Float(value))
            }
        }
    }
}

fn validate_number(value: Value) -> Result<(), RangeError> {
    if value.is_int() || value.is_float() {
        Ok(())
    } else {
        Err(bound_error(value))
    }
}

fn bound_error(value: Value) -> RangeError {
    RangeError::runtime(format!(
        "Range bound must be a number, got {}",
        value_type_name(value)
    ))
}

fn number_as_f64(value: Value) -> Option<f64> {
    if value.is_int() {
        value.to_i64().map(|number| number as f64)
    } else if value.is_float() {
        Some(value.as_f64())
    } else {
        None
    }
}
