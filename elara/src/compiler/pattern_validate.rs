use std::collections::BTreeSet;

use crate::ast::{EnumPatternPayload, FieldPattern, Pattern, PatternKind, Span, TypeExprKind};
use crate::status::ElaraStatus;
use crate::types::decl::{
    EnumTypeDecl, FieldInfo, ModuleTypes, StructTypeDecl, TypeDeclKind, is_builtin_type,
};

use super::CompileError;

pub fn validate_pattern(pattern: &Pattern, types: &ModuleTypes) -> Result<(), CompileError> {
    match &pattern.kind {
        PatternKind::Wildcard | PatternKind::Literal(_) | PatternKind::Ident { .. } => Ok(()),
        PatternKind::Tuple(elements) => {
            for element in elements {
                validate_pattern(element, types)?;
            }
            Ok(())
        }
        PatternKind::Array { elements, .. } => {
            for element in elements {
                validate_pattern(element, types)?;
            }
            Ok(())
        }
        PatternKind::Or(alternatives) => {
            if let Some(first) = alternatives.first() {
                let first_names = pattern_bound_names(first);
                for alternative in &alternatives[1..] {
                    if pattern_bound_names(alternative) != first_names {
                        return Err(syntax_error(
                            "Alternative patterns must bind the same names",
                            pattern.span,
                        ));
                    }
                }
            }
            for alternative in alternatives {
                validate_pattern(alternative, types)?;
            }
            Ok(())
        }
        PatternKind::Struct {
            name,
            fields,
            has_rest,
        } => {
            let declaration = resolve_struct(name, types, pattern.span)?;
            validate_named_fields(
                fields,
                *has_rest,
                &declaration.fields,
                name,
                types,
                pattern.span,
            )
        }
        PatternKind::Enum {
            type_name,
            variant,
            payload,
        } => {
            let declaration = resolve_enum(type_name, types, pattern.span)?;
            let Some(variant_decl) = declaration
                .variants
                .iter()
                .find(|candidate| candidate.name == *variant)
            else {
                return Err(type_error(
                    format!("Unknown variant '{}' for type '{}'", variant, type_name),
                    pattern.span,
                ));
            };
            match payload {
                EnumPatternPayload::Unit => {
                    if !variant_decl.fields.is_empty() {
                        return Err(syntax_error(
                            format!(
                                "Variant '{}' expects {} fields, got 0",
                                variant,
                                variant_decl.fields.len()
                            ),
                            pattern.span,
                        ));
                    }
                    Ok(())
                }
                EnumPatternPayload::Tuple(elements) => {
                    if elements.len() != variant_decl.fields.len() {
                        return Err(syntax_error(
                            format!(
                                "Variant '{}' expects {} fields, got {}",
                                variant,
                                variant_decl.fields.len(),
                                elements.len()
                            ),
                            pattern.span,
                        ));
                    }
                    for element in elements {
                        validate_pattern(element, types)?;
                    }
                    Ok(())
                }
                EnumPatternPayload::Struct { fields, has_rest } => validate_named_fields(
                    fields,
                    *has_rest,
                    &variant_decl.fields,
                    type_name,
                    types,
                    pattern.span,
                ),
            }
        }
    }
}

fn pattern_bound_names(pattern: &Pattern) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    collect_bound_names(pattern, &mut names);
    names
}

fn collect_bound_names(pattern: &Pattern, names: &mut BTreeSet<String>) {
    match &pattern.kind {
        PatternKind::Wildcard | PatternKind::Literal(_) => {}
        PatternKind::Ident { name, .. } => {
            names.insert(name.clone());
        }
        PatternKind::Tuple(elements) => {
            for element in elements {
                collect_bound_names(element, names);
            }
        }
        PatternKind::Array { elements, rest } => {
            for element in elements {
                collect_bound_names(element, names);
            }
            if let Some(Some(name)) = rest {
                names.insert(name.clone());
            }
        }
        PatternKind::Struct { fields, .. } => {
            for field in fields {
                collect_bound_names(&field.pattern, names);
            }
        }
        PatternKind::Enum { payload, .. } => match payload {
            EnumPatternPayload::Unit => {}
            EnumPatternPayload::Tuple(elements) => {
                for element in elements {
                    collect_bound_names(element, names);
                }
            }
            EnumPatternPayload::Struct { fields, .. } => {
                for field in fields {
                    collect_bound_names(&field.pattern, names);
                }
            }
        },
        PatternKind::Or(alternatives) => {
            for alternative in alternatives {
                collect_bound_names(alternative, names);
            }
        }
    }
}

fn validate_named_fields(
    fields: &[FieldPattern],
    has_rest: bool,
    declared: &[FieldInfo],
    type_name: &str,
    types: &ModuleTypes,
    pattern_span: Span,
) -> Result<(), CompileError> {
    let mut seen = BTreeSet::new();
    for field in fields {
        if !seen.insert(field.name.clone()) {
            return Err(syntax_error(
                format!("Duplicate field '{}' in pattern", field.name),
                field.span,
            ));
        }
        if !declared
            .iter()
            .any(|candidate| candidate.name == field.name)
        {
            return Err(type_error(
                format!("Unknown field '{}' for type '{}'", field.name, type_name),
                field.span,
            ));
        }
        validate_pattern(&field.pattern, types)?;
    }
    if !has_rest && seen.len() != declared.len() {
        return Err(type_error(
            "Struct pattern must mention every field or use '..'",
            pattern_span,
        ));
    }
    Ok(())
}

fn resolve_struct<'a>(
    name: &str,
    types: &'a ModuleTypes,
    span: Span,
) -> Result<&'a StructTypeDecl, CompileError> {
    resolve_struct_inner(name, name, types, span)
}

fn resolve_struct_inner<'a>(
    name: &str,
    original: &str,
    types: &'a ModuleTypes,
    span: Span,
) -> Result<&'a StructTypeDecl, CompileError> {
    let Some(declaration) = types.get(name) else {
        if is_builtin_type(name) {
            return Err(type_error(format!("{original} is not a struct"), span));
        }
        return Err(unknown_type(name, span));
    };
    match &declaration.kind {
        TypeDeclKind::Struct(struct_decl) => Ok(struct_decl),
        TypeDeclKind::Enum(_) => Err(type_error(format!("{original} is not a struct"), span)),
        TypeDeclKind::Alias(alias) => match &alias.kind {
            TypeExprKind::Named(target) => resolve_struct_inner(target, original, types, span),
            _ => Err(type_error(format!("{original} is not a struct"), span)),
        },
    }
}

fn resolve_enum<'a>(
    name: &str,
    types: &'a ModuleTypes,
    span: Span,
) -> Result<&'a EnumTypeDecl, CompileError> {
    resolve_enum_inner(name, name, types, span)
}

fn resolve_enum_inner<'a>(
    name: &str,
    original: &str,
    types: &'a ModuleTypes,
    span: Span,
) -> Result<&'a EnumTypeDecl, CompileError> {
    let Some(declaration) = types.get(name) else {
        if is_builtin_type(name) {
            return Err(type_error(format!("{original} is not an enum"), span));
        }
        return Err(unknown_type(name, span));
    };
    match &declaration.kind {
        TypeDeclKind::Enum(enum_decl) => Ok(enum_decl),
        TypeDeclKind::Struct(_) => Err(type_error(format!("{original} is not an enum"), span)),
        TypeDeclKind::Alias(alias) => match &alias.kind {
            TypeExprKind::Named(target) => resolve_enum_inner(target, original, types, span),
            _ => Err(type_error(format!("{original} is not an enum"), span)),
        },
    }
}

fn unknown_type(name: &str, span: Span) -> CompileError {
    type_error(format!("Unknown type '{name}'"), span)
}

fn type_error(message: impl Into<String>, span: Span) -> CompileError {
    CompileError::at(ElaraStatus::ErrType, message, span)
}

fn syntax_error(message: impl Into<String>, span: Span) -> CompileError {
    CompileError::at(ElaraStatus::ErrSyntax, message, span)
}
