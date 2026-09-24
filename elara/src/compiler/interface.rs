use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{TypeExpr, TypeExprKind};
use crate::types::decl::{ModuleTypes, TypeDeclInfo, TypeDeclKind, is_builtin_type};

use super::ir::{CompiledExport, CompiledExportKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModuleValueKind {
    Let,
    Const,
    Function,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModuleInterface {
    pub values: BTreeMap<String, ModuleValueKind>,
    pub exported_types: BTreeSet<String>,
    pub types: BTreeMap<String, TypeDeclInfo>,
    pub native: bool,
}

impl ModuleInterface {
    #[must_use]
    pub fn native() -> Self {
        Self {
            native: true,
            ..Self::default()
        }
    }

    #[must_use]
    pub fn intrinsic() -> Self {
        Self::default()
    }

    #[must_use]
    pub const fn is_native(&self) -> bool {
        self.native
    }

    #[must_use]
    pub fn has_value(&self, name: &str) -> bool {
        self.values.contains_key(name)
    }

    #[must_use]
    pub fn has_type(&self, name: &str) -> bool {
        self.exported_types.contains(name)
    }

    #[must_use]
    pub fn value_kind(&self, name: &str) -> Option<ModuleValueKind> {
        self.values.get(name).copied()
    }
}

pub(super) fn build_module_interface(
    exports: &[CompiledExport],
    types: &ModuleTypes,
) -> ModuleInterface {
    let mut interface = ModuleInterface::default();
    for export in exports {
        match &export.kind {
            CompiledExportKind::Snapshot { .. } => {
                interface
                    .values
                    .insert(export.name.clone(), ModuleValueKind::Let);
            }
            CompiledExportKind::Const { .. } => {
                interface
                    .values
                    .insert(export.name.clone(), ModuleValueKind::Const);
            }
            CompiledExportKind::Function => {
                interface
                    .values
                    .insert(export.name.clone(), ModuleValueKind::Function);
            }
            CompiledExportKind::Type => {
                interface.exported_types.insert(export.name.clone());
            }
        }
    }
    for (name, declaration) in types.iter() {
        interface.types.insert(name.clone(), declaration.clone());
    }
    for name in &interface.exported_types {
        let expanded = types.resolve_alias(name).cloned();
        if let Some(expanded) = expanded
            && let Some(declaration) = interface.types.get_mut(name)
            && matches!(&declaration.kind, TypeDeclKind::Alias(_))
        {
            declaration.kind = TypeDeclKind::Alias(expanded);
        }
    }
    interface
}

pub(super) fn import_interface_type(
    imported: &mut BTreeMap<String, TypeDeclInfo>,
    interface: &ModuleInterface,
    export_name: &str,
    local_name: &str,
) {
    let Some(declaration) = interface.types.get(export_name) else {
        return;
    };
    imported.insert(
        local_name.to_string(),
        rename_type_decl(declaration, local_name),
    );
    let mut seen = BTreeSet::new();
    collect_interface_dependencies(imported, interface, declaration, &mut seen);
}

fn collect_interface_dependencies(
    imported: &mut BTreeMap<String, TypeDeclInfo>,
    interface: &ModuleInterface,
    declaration: &TypeDeclInfo,
    seen: &mut BTreeSet<String>,
) {
    let mut references = Vec::new();
    collect_decl_references(declaration, &mut references);
    for reference in references {
        if is_builtin_type(&reference)
            || reference == declaration.name
            || !seen.insert(reference.clone())
        {
            continue;
        }
        let Some(dependency) = interface.types.get(&reference) else {
            continue;
        };
        if !imported.contains_key(&reference) {
            imported.insert(reference.clone(), dependency.clone());
        }
        let dependency = dependency.clone();
        collect_interface_dependencies(imported, interface, &dependency, seen);
    }
}

fn rename_type_decl(declaration: &TypeDeclInfo, local_name: &str) -> TypeDeclInfo {
    let mut renamed = declaration.clone();
    renamed.name = local_name.to_string();
    match &mut renamed.kind {
        TypeDeclKind::Struct(declaration) => declaration.name = local_name.to_string(),
        TypeDeclKind::Enum(declaration) => declaration.name = local_name.to_string(),
        TypeDeclKind::Alias(_) => {}
    }
    renamed
}

fn collect_decl_references(declaration: &TypeDeclInfo, references: &mut Vec<String>) {
    match &declaration.kind {
        TypeDeclKind::Struct(declaration) => {
            for field in &declaration.fields {
                collect_type_references(&field.ty, references);
            }
        }
        TypeDeclKind::Enum(declaration) => {
            for variant in &declaration.variants {
                for field in &variant.fields {
                    collect_type_references(&field.ty, references);
                }
            }
        }
        TypeDeclKind::Alias(alias) => collect_type_references(alias, references),
    }
}

fn collect_type_references(ty: &TypeExpr, references: &mut Vec<String>) {
    match &ty.kind {
        TypeExprKind::Named(name) => references.push(name.clone()),
        TypeExprKind::Optional(inner) => collect_type_references(inner, references),
        TypeExprKind::Tuple(elements) => {
            for element in elements {
                collect_type_references(element, references);
            }
        }
    }
}
