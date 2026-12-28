use crate::ast::{TypeExpr, TypeExprKind};

use super::decl::{ModuleTypes, TypeDeclKind, TypeError};
use super::info::TypeTag;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaticType {
    Any,
    Builtin(TypeTag),
    Optional(Box<StaticType>),
    Tuple(Vec<StaticType>),
    Struct(String),
    Enum(String),
}

impl StaticType {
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
                    let rendered: Vec<String> = elements.iter().map(StaticType::render).collect();
                    format!("({})", rendered.join(", "))
                }
            }
            Self::Struct(name) | Self::Enum(name) => name.clone(),
        }
    }

    #[must_use]
    pub fn is_any(&self) -> bool {
        matches!(self, Self::Any)
    }

    #[must_use]
    pub fn is_optional(&self) -> bool {
        matches!(self, Self::Optional(_))
    }

    #[must_use]
    pub fn is_nil(&self) -> bool {
        matches!(self, Self::Builtin(TypeTag::Nil))
    }
}

#[must_use]
pub fn assignable(expected: &StaticType, actual: &StaticType) -> bool {
    if matches!(expected, StaticType::Any) || matches!(actual, StaticType::Any) {
        return true;
    }
    match (expected, actual) {
        (StaticType::Optional(expected_inner), StaticType::Optional(actual_inner)) => {
            assignable(expected_inner, actual_inner)
        }
        (StaticType::Optional(expected_inner), _) => {
            actual.is_nil() || assignable(expected_inner, actual)
        }
        (_, StaticType::Optional(_)) => false,
        (StaticType::Tuple(expected), StaticType::Tuple(actual)) => {
            expected.len() == actual.len()
                && expected
                    .iter()
                    .zip(actual)
                    .all(|(expected, actual)| assignable(expected, actual))
        }
        _ => expected == actual,
    }
}

pub fn resolve_annotation(ty: &TypeExpr, types: &ModuleTypes) -> Result<StaticType, TypeError> {
    match &ty.kind {
        TypeExprKind::Named(name) => resolve_named_type(name, ty, types),
        TypeExprKind::Optional(inner) => {
            let inner = resolve_annotation(inner, types)?;
            match inner {
                StaticType::Any | StaticType::Optional(_) => Ok(inner),
                other => Ok(StaticType::Optional(Box::new(other))),
            }
        }
        TypeExprKind::Tuple(elements) => {
            let mut resolved = Vec::with_capacity(elements.len());
            for element in elements {
                resolved.push(resolve_annotation(element, types)?);
            }
            Ok(StaticType::Tuple(resolved))
        }
    }
}

fn resolve_named_type(
    name: &str,
    expr: &TypeExpr,
    types: &ModuleTypes,
) -> Result<StaticType, TypeError> {
    if name == "any" {
        return Ok(StaticType::Any);
    }
    if let Some(tag) = builtin_type_tag(name) {
        return Ok(StaticType::Builtin(tag));
    }
    if let Some(alias) = types.resolve_alias(name) {
        return resolve_annotation(alias, types);
    }
    let Some(declaration) = types.get(name) else {
        return Err(TypeError::new(format!("Unknown type '{name}'"), expr.span));
    };
    match &declaration.kind {
        TypeDeclKind::Struct(_) => Ok(StaticType::Struct(name.to_string())),
        TypeDeclKind::Enum(_) => Ok(StaticType::Enum(name.to_string())),
        TypeDeclKind::Alias(alias) => resolve_annotation(alias, types),
    }
}

fn builtin_type_tag(name: &str) -> Option<TypeTag> {
    match name {
        "nil" => Some(TypeTag::Nil),
        "bool" => Some(TypeTag::Bool),
        "int" => Some(TypeTag::Int),
        "float" => Some(TypeTag::Float),
        "string" => Some(TypeTag::String),
        "array" => Some(TypeTag::Array),
        "table" => Some(TypeTag::Table),
        "function" => Some(TypeTag::Function),
        "fiber" => Some(TypeTag::Fiber),
        "userdata" => Some(TypeTag::Userdata),
        _ => None,
    }
}
