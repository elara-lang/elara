use core::fmt;

use crate::ast::Pattern;
use crate::status::ElaraStatus;
use crate::types::decl::ModuleTypes;
use crate::value::Value;

use super::destructure::match_pattern_bindings;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchRuntimeError {
    pub status: ElaraStatus,
    pub message: String,
}

impl MatchRuntimeError {
    fn runtime(message: impl Into<String>) -> Self {
        Self {
            status: ElaraStatus::ErrRuntime,
            message: message.into(),
        }
    }
}

impl fmt::Display for MatchRuntimeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for MatchRuntimeError {}

#[derive(Debug, Clone, PartialEq)]
pub struct MatchSuccess {
    pub arm_index: usize,
    pub value: Value,
    pub bindings: Vec<(String, Value)>,
}

pub trait MatchArm {
    fn pattern(&self) -> &Pattern;

    fn evaluate_guard(&mut self, bindings: &[(String, Value)]) -> Result<bool, MatchRuntimeError> {
        let _ = bindings;
        Ok(true)
    }

    fn evaluate_body(&mut self, bindings: &[(String, Value)]) -> Result<Value, MatchRuntimeError>;
}

pub fn evaluate_match<'a>(
    scrutinee: Value,
    types: &ModuleTypes,
    arms: &mut [Box<dyn MatchArm + 'a>],
) -> Result<MatchSuccess, MatchRuntimeError> {
    for (arm_index, arm) in arms.iter_mut().enumerate() {
        let Some(bindings) = match_pattern_bindings(arm.pattern(), scrutinee, types) else {
            continue;
        };
        if !arm.evaluate_guard(&bindings)? {
            continue;
        }
        let value = arm.evaluate_body(&bindings)?;
        return Ok(MatchSuccess {
            arm_index,
            value,
            bindings,
        });
    }
    Err(MatchRuntimeError::runtime("Non-exhaustive match"))
}
