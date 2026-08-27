use core::fmt;

use crate::ast::TypeExpr;
use crate::status::ElaraStatus;
use crate::types::decl::{ModuleTypes, TypeError};
use crate::types::info::TypeTag;
use crate::types::static_type::{StaticType, resolve_annotation};
use crate::value::{ObjTuple, ObjType, Value};

mod boundaries;
mod names;

pub use boundaries::{
    check_binding, check_call_arguments, check_enum_construction, check_method_self,
    check_parameter, check_pattern_binding, check_return, check_struct_construction,
    check_struct_field_assignment, pattern_binding_matches,
};
pub use names::value_type_name;

use names::{value_enum_name, value_struct_name};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeTypeError {
    pub status: ElaraStatus,
    pub message: String,
}

impl RuntimeTypeError {
    fn new(status: ElaraStatus, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }

    fn mismatch(expected: &RuntimeType, actual: &str) -> Self {
        Self::new(
            ElaraStatus::ErrRuntime,
            format!(
                "Type mismatch: expected {}, got {actual}",
                expected.render()
            ),
        )
    }

    fn from_type_error(error: TypeError) -> Self {
        Self::new(error.status, error.message)
    }
}

impl fmt::Display for RuntimeTypeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for RuntimeTypeError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeType {
    Any,
    Builtin(TypeTag),
    Optional(Box<RuntimeType>),
    Tuple(Vec<RuntimeType>),
    Struct(String),
    Enum(String),
}

impl RuntimeType {
    #[must_use]
    pub fn render(&self) -> String {
        match self {
            Self::Any => "any".to_string(),
            Self::Builtin(tag) => tag.builtin_name().unwrap_or("any").to_string(),
            Self::Optional(inner) => format!("{}?", inner.render()),
            Self::Tuple(elements) => {
                if elements.is_empty() {
                    "()".to_string()
                } else if elements.len() == 1 {
                    format!("({},)", elements[0].render())
                } else {
                    let rendered: Vec<String> = elements.iter().map(RuntimeType::render).collect();
                    format!("({})", rendered.join(", "))
                }
            }
            Self::Struct(name) | Self::Enum(name) => name.clone(),
        }
    }
}

impl From<&StaticType> for RuntimeType {
    fn from(ty: &StaticType) -> Self {
        match ty {
            StaticType::Any => Self::Any,
            StaticType::Builtin(tag) => Self::Builtin(*tag),
            StaticType::Optional(inner) => Self::Optional(Box::new(Self::from(inner.as_ref()))),
            StaticType::Tuple(elements) => Self::Tuple(elements.iter().map(Self::from).collect()),
            StaticType::Struct(name) => Self::Struct(name.clone()),
            StaticType::Enum(name) => Self::Enum(name.clone()),
        }
    }
}

pub fn resolve_runtime_type(
    ty: &TypeExpr,
    types: &ModuleTypes,
) -> Result<RuntimeType, RuntimeTypeError> {
    let resolved = resolve_annotation(ty, types).map_err(RuntimeTypeError::from_type_error)?;
    Ok(RuntimeType::from(&resolved))
}

#[must_use]
pub fn matches_runtime_type(value: Value, expected: &RuntimeType) -> bool {
    match expected {
        RuntimeType::Any => true,
        RuntimeType::Optional(inner) => value.is_nil() || matches_runtime_type(value, inner),
        RuntimeType::Builtin(tag) => matches_builtin(value, *tag),
        RuntimeType::Tuple(elements) => matches_tuple(value, elements),
        RuntimeType::Struct(expected_name) => {
            value_struct_name(value).is_some_and(|name| name == *expected_name)
        }
        RuntimeType::Enum(expected_name) => {
            value_enum_name(value).is_some_and(|name| name == *expected_name)
        }
    }
}

pub fn check_runtime_value(value: Value, expected: &RuntimeType) -> Result<(), RuntimeTypeError> {
    if matches_runtime_type(value, expected) {
        Ok(())
    } else {
        Err(RuntimeTypeError::mismatch(
            expected,
            &value_type_name(value),
        ))
    }
}

fn matches_builtin(value: Value, tag: TypeTag) -> bool {
    match tag {
        TypeTag::Any => true,
        TypeTag::Nil => value.is_nil(),
        TypeTag::Bool => value.is_bool(),
        TypeTag::Int => value.is_int(),
        TypeTag::Float => value.is_float(),
        TypeTag::String => value.is_obj_type(ObjType::String),
        TypeTag::Array => value.is_obj_type(ObjType::Array),
        TypeTag::Table => value.is_obj_type(ObjType::Table),
        TypeTag::Function => {
            value.is_obj_type(ObjType::Closure) || value.is_obj_type(ObjType::NativeFn)
        }
        TypeTag::Fiber => value.is_obj_type(ObjType::Fiber),
        TypeTag::Userdata => value.is_obj_type(ObjType::Userdata),
        TypeTag::Struct | TypeTag::Enum | TypeTag::Tuple => false,
    }
}

fn matches_tuple(value: Value, elements: &[RuntimeType]) -> bool {
    if !value.is_obj_type(ObjType::Tuple) {
        return false;
    }
    // SAFETY: The value tag was verified as ObjType::Tuple, so it points to a
    // live ObjTuple with initialized inline Value slots.
    let values = unsafe { (*value.as_obj().cast::<ObjTuple>()).values() };
    values.len() == elements.len()
        && values
            .iter()
            .zip(elements)
            .all(|(value, expected)| matches_runtime_type(*value, expected))
}
