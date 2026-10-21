use crate::compiler::{IterableIterator, IterableValue};
use crate::status::ElaraStatus;
use crate::types::value_type_name;
use crate::value::Value;

use super::RaisedError;
use super::runtime::Vm;

pub(super) enum LoopStep {
    Fallthrough,
    Jump(usize),
}

fn reg(regs: &[Value], index: u8) -> Result<Value, RaisedError> {
    regs.get(index as usize)
        .copied()
        .ok_or_else(|| RaisedError::runtime("Register out of bounds", Value::NIL))
}

fn set_reg(regs: &mut [Value], index: u8, value: Value) -> Result<(), RaisedError> {
    let Some(slot) = regs.get_mut(index as usize) else {
        return Err(RaisedError::runtime("Register out of bounds", Value::NIL));
    };
    *slot = value;
    Ok(())
}

fn number_f64(value: Value) -> Option<f64> {
    if value.is_int() {
        value.to_i64().map(|integer| integer as f64)
    } else if value.is_float() {
        Some(value.as_f64())
    } else {
        None
    }
}

fn bound_error(value: Value) -> RaisedError {
    RaisedError::at(
        ElaraStatus::ErrRuntime,
        format!(
            "Range bound must be a number, got {}",
            value_type_name(value)
        ),
        Value::NIL,
    )
}

fn target_from(pc: usize, offset: i32, code_count: usize) -> Result<usize, RaisedError> {
    let target = pc as i64 + 1 + i64::from(offset);
    if target < 0 || target >= code_count as i64 {
        return Err(RaisedError::runtime(
            "Jump target out of bounds",
            Value::NIL,
        ));
    }
    Ok(target as usize)
}

fn range_inclusive(value: Value) -> bool {
    if value.is_nil() {
        false
    } else if value.is_bool() {
        value.as_bool()
    } else if let Some(integer) = value.to_i64() {
        integer != 0
    } else {
        value.is_truthy()
    }
}

fn within_int(current: i64, limit: i64, step: i64, inclusive: bool) -> bool {
    if step > 0 {
        if inclusive {
            current <= limit
        } else {
            current < limit
        }
    } else if inclusive {
        current >= limit
    } else {
        current > limit
    }
}

fn within_float(current: f64, limit: f64, step: f64, inclusive: bool) -> bool {
    if step > 0.0 {
        if inclusive {
            current <= limit
        } else {
            current < limit
        }
    } else if inclusive {
        current >= limit
    } else {
        current > limit
    }
}

impl Vm<'_> {
    pub(super) fn for_prep(
        &mut self,
        regs: &mut [Value],
        a: u8,
        offset: i32,
        pc: usize,
        code_count: usize,
    ) -> Result<LoopStep, RaisedError> {
        let start = reg(regs, a)?;
        let limit = reg(regs, a + 1)?;
        let step_value = reg(regs, a + 2)?;
        let inclusive = range_inclusive(reg(regs, a + 3)?);
        if !start.is_number() {
            return Err(bound_error(start));
        }
        if !limit.is_number() {
            return Err(bound_error(limit));
        }
        let step = if step_value.is_nil() {
            Value::from_i48(1)
        } else {
            if !step_value.is_number() {
                return Err(bound_error(step_value));
            }
            step_value
        };
        let float_mode = start.is_float() || limit.is_float() || step.is_float();
        let out_of_bounds = if float_mode {
            let start_f = number_f64(start).ok_or_else(|| bound_error(start))?;
            let limit_f = number_f64(limit).ok_or_else(|| bound_error(limit))?;
            let step_f = number_f64(step).ok_or_else(|| bound_error(step))?;
            if step_f == 0.0 {
                return Err(RaisedError::runtime(
                    "Range step cannot be zero",
                    Value::NIL,
                ));
            }
            set_reg(regs, a, Value::from_f64(start_f))?;
            set_reg(regs, a + 1, Value::from_f64(limit_f))?;
            set_reg(regs, a + 2, Value::from_f64(step_f))?;
            set_reg(regs, a + 3, Value::from_bool(inclusive))?;
            !within_float(start_f, limit_f, step_f, inclusive)
        } else {
            let start_i = start.to_i64().ok_or_else(|| bound_error(start))?;
            let limit_i = limit.to_i64().ok_or_else(|| bound_error(limit))?;
            let step_i = step.to_i64().ok_or_else(|| bound_error(step))?;
            if step_i == 0 {
                return Err(RaisedError::runtime(
                    "Range step cannot be zero",
                    Value::NIL,
                ));
            }
            let start_value = self.integer_value(start_i)?;
            let limit_value = self.integer_value(limit_i)?;
            let step_value = self.integer_value(step_i)?;
            set_reg(regs, a, start_value)?;
            set_reg(regs, a + 1, limit_value)?;
            set_reg(regs, a + 2, step_value)?;
            set_reg(regs, a + 3, Value::from_bool(inclusive))?;
            !within_int(start_i, limit_i, step_i, inclusive)
        };
        if out_of_bounds {
            Ok(LoopStep::Jump(target_from(pc, offset, code_count)?))
        } else {
            Ok(LoopStep::Fallthrough)
        }
    }

    pub(super) fn for_loop(
        &mut self,
        regs: &mut [Value],
        a: u8,
        offset: i32,
        pc: usize,
        code_count: usize,
    ) -> Result<LoopStep, RaisedError> {
        let current = reg(regs, a)?;
        let limit = reg(regs, a + 1)?;
        let step = reg(regs, a + 2)?;
        let inclusive = range_inclusive(reg(regs, a + 3)?);
        if !current.is_number() {
            return Err(bound_error(current));
        }
        if !limit.is_number() {
            return Err(bound_error(limit));
        }
        if !step.is_number() {
            return Err(bound_error(step));
        }
        let float_mode = current.is_float() || limit.is_float() || step.is_float();
        let within = if float_mode {
            let current_f = number_f64(current).ok_or_else(|| bound_error(current))?;
            let limit_f = number_f64(limit).ok_or_else(|| bound_error(limit))?;
            let step_f = number_f64(step).ok_or_else(|| bound_error(step))?;
            let next = current_f + step_f;
            if within_float(next, limit_f, step_f, inclusive) {
                set_reg(regs, a, Value::from_f64(next))?;
                true
            } else {
                false
            }
        } else {
            let current_i = current.to_i64().ok_or_else(|| bound_error(current))?;
            let limit_i = limit.to_i64().ok_or_else(|| bound_error(limit))?;
            let step_i = step.to_i64().ok_or_else(|| bound_error(step))?;
            let next = current_i.wrapping_add(step_i);
            if within_int(next, limit_i, step_i, inclusive) {
                let value = self.integer_value(next)?;
                set_reg(regs, a, value)?;
                true
            } else {
                false
            }
        };
        if within {
            Ok(LoopStep::Jump(target_from(pc, offset, code_count)?))
        } else {
            Ok(LoopStep::Fallthrough)
        }
    }

    pub(super) fn for_in(
        &mut self,
        frame_id: u64,
        regs: &mut [Value],
        a: u8,
        offset: i32,
        pc: usize,
        code_count: usize,
    ) -> Result<LoopStep, RaisedError> {
        let key = (frame_id, a);
        if let std::collections::btree_map::Entry::Vacant(entry) = self.iterators.entry(key) {
            let iterable = reg(regs, a + 1)?;
            let iterator = IterableIterator::new(iterable, true)
                .map_err(|error| RaisedError::at(error.status, error.message, Value::NIL))?;
            entry.insert(iterator);
        }
        let item = {
            let iterator = self.iterators.get_mut(&key).expect("iterator inserted");
            iterator
                .next_item()
                .map_err(|error| RaisedError::at(error.status, error.message, Value::NIL))?
        };
        let Some(item) = item else {
            self.iterators.remove(&key);
            return Ok(LoopStep::Jump(target_from(pc, offset, code_count)?));
        };
        let key_value = match item.key {
            Some(IterableValue::Value(value)) => value,
            Some(IterableValue::Int(index)) => Value::from_i48(index),
            Some(IterableValue::Byte(byte)) => self.new_string(&[byte])?,
            None => Value::NIL,
        };
        let value = match item.value {
            IterableValue::Value(value) => value,
            IterableValue::Int(index) => Value::from_i48(index),
            IterableValue::Byte(byte) => self.new_string(&[byte])?,
        };
        set_reg(regs, a + 2, key_value)?;
        set_reg(regs, a + 3, value)?;
        let cursor = reg(regs, a)?.to_i64().unwrap_or(0).wrapping_add(1);
        set_reg(regs, a, Value::from_i48(cursor))?;
        Ok(LoopStep::Fallthrough)
    }
}
