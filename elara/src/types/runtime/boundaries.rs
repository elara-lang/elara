use crate::ast::{FnParams, TypeExpr};
use crate::types::decl::{ModuleTypes, TypeDeclKind};
use crate::types::runtime::{
    RuntimeType, RuntimeTypeError, check_runtime_value, matches_runtime_type, resolve_runtime_type,
};
use crate::value::Value;

pub fn check_binding(
    value: Value,
    annotation: Option<&TypeExpr>,
    types: &ModuleTypes,
) -> Result<(), RuntimeTypeError> {
    check_optional_annotation(value, annotation, types)
}

pub fn check_parameter(
    value: Value,
    annotation: Option<&TypeExpr>,
    types: &ModuleTypes,
) -> Result<(), RuntimeTypeError> {
    check_optional_annotation(value, annotation, types)
}

pub fn check_call_arguments(
    params: &FnParams,
    args: &[Value],
    types: &ModuleTypes,
) -> Result<(), RuntimeTypeError> {
    for (param, value) in params.params.iter().zip(args) {
        check_parameter(*value, param.ty.as_ref(), types)?;
    }
    Ok(())
}

pub fn check_return(
    value: Value,
    annotation: Option<&TypeExpr>,
    types: &ModuleTypes,
) -> Result<(), RuntimeTypeError> {
    check_optional_annotation(value, annotation, types)
}

pub fn check_method_self(
    value: Value,
    method_type: &str,
    types: &ModuleTypes,
) -> Result<(), RuntimeTypeError> {
    let expected = match types.get(method_type) {
        Some(declaration) => match &declaration.kind {
            TypeDeclKind::Struct(_) => RuntimeType::Struct(method_type.to_string()),
            TypeDeclKind::Enum(_) => RuntimeType::Enum(method_type.to_string()),
            TypeDeclKind::Alias(alias) => resolve_runtime_type(alias, types)?,
        },
        None => RuntimeType::Struct(method_type.to_string()),
    };
    check_runtime_value(value, &expected)
}

pub fn check_struct_construction(
    struct_name: &str,
    fields: &[(&str, Value)],
    types: &ModuleTypes,
) -> Result<(), RuntimeTypeError> {
    let Some(declaration) = types.get(struct_name) else {
        return Ok(());
    };
    let TypeDeclKind::Struct(struct_decl) = &declaration.kind else {
        return Ok(());
    };
    for field in &struct_decl.fields {
        let Some((_, value)) = fields
            .iter()
            .rev()
            .find(|(name, _)| *name == field.name.as_str())
        else {
            continue;
        };
        let expected = resolve_runtime_type(&field.ty, types)?;
        check_runtime_value(*value, &expected)?;
    }
    Ok(())
}

pub fn check_struct_field_assignment(
    value: Value,
    struct_name: &str,
    field_name: &str,
    types: &ModuleTypes,
) -> Result<(), RuntimeTypeError> {
    let Some(declaration) = types.get(struct_name) else {
        return Ok(());
    };
    let TypeDeclKind::Struct(struct_decl) = &declaration.kind else {
        return Ok(());
    };
    let Some(field) = struct_decl
        .fields
        .iter()
        .find(|field| field.name == field_name)
    else {
        return Ok(());
    };
    let expected = resolve_runtime_type(&field.ty, types)?;
    check_runtime_value(value, &expected)
}

pub fn check_enum_construction(
    enum_name: &str,
    variant_name: &str,
    args: &[Value],
    types: &ModuleTypes,
) -> Result<(), RuntimeTypeError> {
    let Some(declaration) = types.get(enum_name) else {
        return Ok(());
    };
    let TypeDeclKind::Enum(enum_decl) = &declaration.kind else {
        return Ok(());
    };
    let Some(variant) = enum_decl
        .variants
        .iter()
        .find(|variant| variant.name == variant_name)
    else {
        return Ok(());
    };
    for (field, value) in variant.fields.iter().zip(args) {
        let expected = resolve_runtime_type(&field.ty, types)?;
        check_runtime_value(*value, &expected)?;
    }
    Ok(())
}

pub fn check_pattern_binding(
    value: Value,
    annotation: Option<&TypeExpr>,
    types: &ModuleTypes,
) -> Result<(), RuntimeTypeError> {
    check_optional_annotation(value, annotation, types)
}

#[must_use]
pub fn pattern_binding_matches(
    value: Value,
    annotation: Option<&TypeExpr>,
    types: &ModuleTypes,
) -> bool {
    let Some(annotation) = annotation else {
        return true;
    };
    match resolve_runtime_type(annotation, types) {
        Ok(expected) => matches_runtime_type(value, &expected),
        Err(_) => false,
    }
}

fn check_optional_annotation(
    value: Value,
    annotation: Option<&TypeExpr>,
    types: &ModuleTypes,
) -> Result<(), RuntimeTypeError> {
    let Some(annotation) = annotation else {
        return Ok(());
    };
    let expected = resolve_runtime_type(annotation, types)?;
    check_runtime_value(value, &expected)
}
