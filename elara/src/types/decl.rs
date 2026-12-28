use core::fmt;
use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{
    ExportItem, FieldDecl, Module, Span, StmtKind, TypeDecl, TypeDef, TypeExpr, TypeExprKind,
    VariantDecl,
};
use crate::status::ElaraStatus;

pub const ELARA_MAX_TYPE_NAME: usize = 255;
pub const ELARA_MAX_STRUCT_FIELDS: usize = 255;
pub const ELARA_MAX_ENUM_VARIANTS: usize = 255;

pub const BUILTIN_TYPE_NAMES: &[&str] = &[
    "any", "nil", "bool", "int", "float", "string", "array", "table", "function", "fiber",
    "userdata",
];

#[must_use]
pub fn is_builtin_type(name: &str) -> bool {
    BUILTIN_TYPE_NAMES.contains(&name)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeError {
    pub status: ElaraStatus,
    pub message: String,
    pub line: u32,
    pub column: u32,
}

impl TypeError {
    fn new(message: impl Into<String>, span: Span) -> Self {
        Self {
            status: ElaraStatus::ErrType,
            message: message.into(),
            line: span.line,
            column: span.column,
        }
    }
}

impl fmt::Display for TypeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for TypeError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldInfo {
    pub name: String,
    pub ty: TypeExpr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructTypeDecl {
    pub name: String,
    pub fields: Vec<FieldInfo>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariantInfo {
    pub name: String,
    pub fields: Vec<FieldInfo>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumTypeDecl {
    pub name: String,
    pub variants: Vec<VariantInfo>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeDeclKind {
    Struct(StructTypeDecl),
    Enum(EnumTypeDecl),
    Alias(TypeExpr),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeDeclInfo {
    pub name: String,
    pub kind: TypeDeclKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModuleTypes {
    declarations: BTreeMap<String, TypeDeclInfo>,
}

impl ModuleTypes {
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&TypeDeclInfo> {
        self.declarations.get(name)
    }

    #[must_use]
    pub fn contains(&self, name: &str) -> bool {
        self.declarations.contains_key(name)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.declarations.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.declarations.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &TypeDeclInfo)> {
        self.declarations.iter()
    }

    #[must_use]
    pub fn resolve_alias(&self, name: &str) -> Option<&TypeExpr> {
        let mut current = name;
        for _ in 0..=self.declarations.len() {
            let declaration = self.declarations.get(current)?;
            let TypeDeclKind::Alias(alias) = &declaration.kind else {
                return None;
            };
            match &alias.kind {
                TypeExprKind::Named(target) => {
                    if self
                        .declarations
                        .get(target.as_str())
                        .is_some_and(|decl| matches!(decl.kind, TypeDeclKind::Alias(_)))
                    {
                        current = target.as_str();
                        continue;
                    }
                    return Some(alias);
                }
                _ => return Some(alias),
            }
        }
        None
    }

    pub fn validate_type_expr(&self, ty: &TypeExpr) -> Result<(), TypeError> {
        let lookup = |name: &str| is_builtin_type(name) || self.declarations.contains_key(name);
        validate_type_expr_with(ty, &lookup)
    }
}

pub fn resolve_module(module: &Module) -> Result<ModuleTypes, TypeError> {
    let mut raw_decls: Vec<&TypeDecl> = Vec::new();
    for statement in &module.statements {
        match &statement.kind {
            StmtKind::Type(decl) => raw_decls.push(decl),
            StmtKind::Export(export) => {
                if let ExportItem::Type(decl) = &export.item {
                    raw_decls.push(decl);
                }
            }
            _ => {}
        }
    }

    let mut names = BTreeSet::new();
    for decl in &raw_decls {
        validate_type_name(decl)?;
        if is_builtin_type(&decl.name) {
            return Err(TypeError::new(
                format!("Cannot redeclare built-in type '{}'", decl.name),
                decl.span,
            ));
        }
        if !names.insert(decl.name.clone()) {
            return Err(TypeError::new(
                format!("Duplicate type '{}'", decl.name),
                decl.span,
            ));
        }
    }

    let lookup = |name: &str| is_builtin_type(name) || names.contains(name);
    let mut declarations = BTreeMap::new();
    for decl in raw_decls {
        let kind = match &decl.def {
            TypeDef::Struct(fields) => {
                let context = format!("type '{}'", decl.name);
                let fields = validate_fields(&context, fields, &lookup)?;
                TypeDeclKind::Struct(StructTypeDecl {
                    name: decl.name.clone(),
                    fields,
                    span: decl.span,
                })
            }
            TypeDef::Enum(variants) => {
                let variants = validate_variants(decl, variants, &lookup)?;
                TypeDeclKind::Enum(EnumTypeDecl {
                    name: decl.name.clone(),
                    variants,
                    span: decl.span,
                })
            }
            TypeDef::Alias(ty) => {
                validate_type_expr_with(ty, &lookup)?;
                TypeDeclKind::Alias(ty.clone())
            }
        };
        declarations.insert(
            decl.name.clone(),
            TypeDeclInfo {
                name: decl.name.clone(),
                kind,
                span: decl.span,
            },
        );
    }

    Ok(ModuleTypes { declarations })
}

fn validate_type_name(decl: &TypeDecl) -> Result<(), TypeError> {
    if decl.name.len() > ELARA_MAX_TYPE_NAME {
        return Err(TypeError::new(
            format!(
                "Type name '{}' exceeds maximum length of {} bytes",
                decl.name, ELARA_MAX_TYPE_NAME
            ),
            decl.span,
        ));
    }
    Ok(())
}

fn validate_variants(
    decl: &TypeDecl,
    variants: &[VariantDecl],
    lookup: &impl Fn(&str) -> bool,
) -> Result<Vec<VariantInfo>, TypeError> {
    if variants.is_empty() {
        return Err(TypeError::new(
            format!("Enum '{}' must have at least one variant", decl.name),
            decl.span,
        ));
    }
    if variants.len() > ELARA_MAX_ENUM_VARIANTS {
        return Err(TypeError::new(
            format!(
                "Too many variants in enum '{}' (max {})",
                decl.name, ELARA_MAX_ENUM_VARIANTS
            ),
            decl.span,
        ));
    }

    let mut seen = BTreeSet::new();
    let mut resolved = Vec::with_capacity(variants.len());
    for variant in variants {
        if variant.name.len() > ELARA_MAX_TYPE_NAME {
            return Err(TypeError::new(
                format!(
                    "Variant name '{}' exceeds maximum length of {} bytes",
                    variant.name, ELARA_MAX_TYPE_NAME
                ),
                variant.span,
            ));
        }
        if !seen.insert(variant.name.clone()) {
            return Err(TypeError::new(
                format!(
                    "Duplicate variant '{}' in enum '{}'",
                    variant.name, decl.name
                ),
                variant.span,
            ));
        }
        let context = format!("variant '{}' of enum '{}'", variant.name, decl.name);
        let fields = validate_fields(&context, &variant.fields, lookup)?;
        resolved.push(VariantInfo {
            name: variant.name.clone(),
            fields,
            span: variant.span,
        });
    }
    Ok(resolved)
}

fn validate_fields(
    context: &str,
    fields: &[FieldDecl],
    lookup: &impl Fn(&str) -> bool,
) -> Result<Vec<FieldInfo>, TypeError> {
    if fields.len() > ELARA_MAX_STRUCT_FIELDS {
        return Err(TypeError::new(
            format!(
                "Too many fields in {} (max {})",
                context, ELARA_MAX_STRUCT_FIELDS
            ),
            fields[0].span,
        ));
    }

    let mut seen = BTreeSet::new();
    let mut resolved = Vec::with_capacity(fields.len());
    for field in fields {
        if field.name.len() > ELARA_MAX_TYPE_NAME {
            return Err(TypeError::new(
                format!(
                    "Field name '{}' exceeds maximum length of {} bytes",
                    field.name, ELARA_MAX_TYPE_NAME
                ),
                field.span,
            ));
        }
        if !seen.insert(field.name.clone()) {
            return Err(TypeError::new(
                format!("Duplicate field '{}' in {}", field.name, context),
                field.span,
            ));
        }
        validate_type_expr_with(&field.ty, lookup)?;
        resolved.push(FieldInfo {
            name: field.name.clone(),
            ty: field.ty.clone(),
            span: field.span,
        });
    }
    Ok(resolved)
}

fn validate_type_expr_with(ty: &TypeExpr, lookup: &impl Fn(&str) -> bool) -> Result<(), TypeError> {
    match &ty.kind {
        TypeExprKind::Named(name) => {
            if !lookup(name) {
                return Err(TypeError::new(format!("Unknown type '{name}'"), ty.span));
            }
            Ok(())
        }
        TypeExprKind::Optional(inner) => validate_type_expr_with(inner, lookup),
        TypeExprKind::Tuple(elements) => {
            for element in elements {
                validate_type_expr_with(element, lookup)?;
            }
            Ok(())
        }
    }
}
