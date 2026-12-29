use crate::value::{Value, table_from_entries};

use super::{MathContext, MathError, MathModule};

pub use std::f64::consts::{E, PI, TAU};
pub const INF: f64 = f64::INFINITY;
pub const NAN: f64 = f64::NAN;
pub const MAX_INT: i64 = i64::MAX;
pub const MIN_INT: i64 = i64::MIN;
pub const MAX_I48: i64 = 140_737_488_355_327;
pub const MIN_I48: i64 = -140_737_488_355_328;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MathConstants {
    pub pi: Value,
    pub e: Value,
    pub tau: Value,
    pub inf: Value,
    pub nan: Value,
    pub max_int: Value,
    pub min_int: Value,
    pub max_i48: Value,
    pub min_i48: Value,
}

impl MathModule {
    pub fn constants(&self, context: &mut MathContext<'_>) -> Result<MathConstants, MathError> {
        Ok(MathConstants {
            pi: Value::from_f64(PI),
            e: Value::from_f64(E),
            tau: Value::from_f64(TAU),
            inf: Value::from_f64(INF),
            nan: Value::from_f64(NAN),
            max_int: context.int_value(MAX_INT)?,
            min_int: context.int_value(MIN_INT)?,
            max_i48: Value::from_i48(MAX_I48),
            min_i48: Value::from_i48(MIN_I48),
        })
    }

    pub fn exports(&self, context: &mut MathContext<'_>) -> Result<Value, MathError> {
        let constants = self.constants(context)?;
        let mut entries = Vec::with_capacity(9);
        for (name, value) in [
            ("pi", constants.pi),
            ("e", constants.e),
            ("tau", constants.tau),
            ("inf", constants.inf),
            ("nan", constants.nan),
            ("max_int", constants.max_int),
            ("min_int", constants.min_int),
            ("max_i48", constants.max_i48),
            ("min_i48", constants.min_i48),
        ] {
            entries.push((context.string_value(name)?, value));
        }
        let alloc = &mut *context.alloc;
        let all_objects = &mut *context.all_objects;
        table_from_entries(&entries, alloc, all_objects, context.gc_color)
            .map_err(MathError::from_table_error)
    }
}
