use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{BindingKind, ImportKind, Module, Span, StmtKind};
use crate::parser::KnownTypeNames;
use crate::status::ElaraStatus;
use crate::types::decl::{TypeDeclInfo, TypeDeclKind};

use super::import_scan::parse_top_level_imports;
use super::interface::import_interface_type;
use super::loader::{ModuleResolver, infer_import_alias};
use super::{
    CompileError, CompiledBinding, CompiledImport, CompiledImportBinding,
    CompiledImportBindingKind, Compiler, Symbol, SymbolKind,
};

pub(super) struct PreparedImportBinding {
    pub(super) local_name: String,
    pub(super) export_name: Option<String>,
    pub(super) kind: CompiledImportBindingKind,
    pub(super) span: Span,
}

pub(super) struct PreparedImport {
    pub(super) key: String,
    pub(super) specifier: String,
    pub(super) bindings: Vec<PreparedImportBinding>,
    pub(super) span: Span,
}

pub(super) struct PreparedImports {
    pub(super) imports: Vec<PreparedImport>,
    pub(super) imported_types: BTreeMap<String, TypeDeclInfo>,
}

pub(super) fn pre_scan_imported_types(
    source: &str,
    resolver: &mut ModuleResolver<'_>,
) -> Result<KnownTypeNames, CompileError> {
    let imports = parse_top_level_imports(source)?;
    let mut known = KnownTypeNames::default();
    let mut imported_names = BTreeSet::new();
    for import in &imports {
        match &import.kind {
            ImportKind::Module { specifier, alias } => {
                let local = namespace_alias(specifier, alias.as_deref(), import.span)?;
                register_import_name(&mut imported_names, &local, import.span)?;
                let _ = resolver.resolve(specifier, import.span)?;
            }
            ImportKind::Named { items, specifier } => {
                let mut source_names = BTreeSet::new();
                let mut locals = Vec::with_capacity(items.len());
                for item in items {
                    if !source_names.insert(item.name.clone()) {
                        return Err(CompileError::syntax(
                            format!("Duplicate import '{}'", item.name),
                            item.span,
                        ));
                    }
                    let local = item.alias.clone().unwrap_or_else(|| item.name.clone());
                    register_import_name(&mut imported_names, &local, item.span)?;
                    locals.push(local);
                }
                let (key, interface) = resolver.resolve(specifier, import.span)?;
                if interface.is_native() {
                    continue;
                }
                for (item, local) in items.iter().zip(locals) {
                    if interface.has_type(&item.name) {
                        if let Some(declaration) = interface.types.get(&item.name) {
                            match declaration.kind {
                                TypeDeclKind::Struct(_) => {
                                    known.structs.insert(local);
                                }
                                TypeDeclKind::Enum(_) => {
                                    known.enums.insert(local);
                                }
                                TypeDeclKind::Alias(_) => {
                                    known.aliases.insert(local);
                                }
                            }
                        }
                    } else if !interface.has_value(&item.name) {
                        return Err(CompileError::at(
                            ElaraStatus::ErrModule,
                            format!("Module '{key}' has no export '{}'", item.name),
                            item.span,
                        ));
                    }
                }
            }
        }
    }
    Ok(known)
}

pub(super) fn prepare_imports(
    module: &Module,
    resolver: &mut ModuleResolver<'_>,
) -> Result<PreparedImports, CompileError> {
    let mut imports = Vec::new();
    let mut imported_types = BTreeMap::new();
    let mut imported_names = BTreeSet::new();
    for statement in &module.statements {
        let StmtKind::Import(import) = &statement.kind else {
            continue;
        };
        match &import.kind {
            ImportKind::Module { specifier, alias } => {
                let local = namespace_alias(specifier, alias.as_deref(), import.span)?;
                register_import_name(&mut imported_names, &local, import.span)?;
                let (key, _) = resolver.resolve(specifier, import.span)?;
                imports.push(PreparedImport {
                    key,
                    specifier: specifier.clone(),
                    bindings: vec![PreparedImportBinding {
                        local_name: local,
                        export_name: None,
                        kind: CompiledImportBindingKind::Namespace,
                        span: import.span,
                    }],
                    span: import.span,
                });
            }
            ImportKind::Named { items, specifier } => {
                let mut source_names = BTreeSet::new();
                let mut locals = Vec::with_capacity(items.len());
                for item in items {
                    if !source_names.insert(item.name.clone()) {
                        return Err(CompileError::syntax(
                            format!("Duplicate import '{}'", item.name),
                            item.span,
                        ));
                    }
                    let local = item.alias.clone().unwrap_or_else(|| item.name.clone());
                    register_import_name(&mut imported_names, &local, item.span)?;
                    locals.push(local);
                }
                let (key, interface) = resolver.resolve(specifier, import.span)?;
                let mut bindings = Vec::with_capacity(items.len());
                for (item, local) in items.iter().zip(locals) {
                    let kind = if interface.is_native() || interface.has_value(&item.name) {
                        CompiledImportBindingKind::Value
                    } else if interface.has_type(&item.name) {
                        import_interface_type(&mut imported_types, &interface, &item.name, &local);
                        CompiledImportBindingKind::Type
                    } else {
                        return Err(CompileError::at(
                            ElaraStatus::ErrModule,
                            format!("Module '{key}' has no export '{}'", item.name),
                            item.span,
                        ));
                    };
                    bindings.push(PreparedImportBinding {
                        local_name: local,
                        export_name: Some(item.name.clone()),
                        kind,
                        span: item.span,
                    });
                }
                imports.push(PreparedImport {
                    key,
                    specifier: specifier.clone(),
                    bindings,
                    span: import.span,
                });
            }
        }
    }
    Ok(PreparedImports {
        imports,
        imported_types,
    })
}

fn namespace_alias(
    specifier: &str,
    alias: Option<&str>,
    span: Span,
) -> Result<String, CompileError> {
    match alias {
        Some(alias) => Ok(alias.to_string()),
        None => infer_import_alias(specifier).ok_or_else(|| {
            CompileError::syntax(
                format!("Cannot infer alias for import '{specifier}'; use 'as'"),
                span,
            )
        }),
    }
}

fn register_import_name(
    imported_names: &mut BTreeSet<String>,
    name: &str,
    span: Span,
) -> Result<(), CompileError> {
    if imported_names.insert(name.to_string()) {
        Ok(())
    } else {
        Err(CompileError::syntax(
            format!("Duplicate import '{name}'"),
            span,
        ))
    }
}

impl Compiler {
    pub(super) fn install_imports(
        &mut self,
        prepared: &[PreparedImport],
    ) -> Result<(), CompileError> {
        for import in prepared {
            let mut bindings = Vec::with_capacity(import.bindings.len());
            for binding in &import.bindings {
                let register = if binding.kind == CompiledImportBindingKind::Type {
                    None
                } else {
                    let register = self.allocate_register(binding.span)?;
                    self.insert_symbol_current(
                        binding.local_name.clone(),
                        Symbol {
                            kind: SymbolKind::Let,
                            register: Some(register),
                            const_value: None,
                            annotation: None,
                        },
                    );
                    self.record_binding(CompiledBinding {
                        name: binding.local_name.clone(),
                        kind: BindingKind::Let,
                        mutable: false,
                        register: Some(register),
                        const_value: None,
                        initialized_to_nil: false,
                        scope_depth: self.current_scope_depth(),
                        fresh_per_iteration: false,
                    });
                    Some(register)
                };
                bindings.push(CompiledImportBinding {
                    local_name: binding.local_name.clone(),
                    export_name: binding.export_name.clone(),
                    kind: binding.kind,
                    register,
                    span: binding.span,
                });
            }
            self.module_imports.push(CompiledImport {
                key: import.key.clone(),
                specifier: import.specifier.clone(),
                bindings,
                span: import.span,
            });
        }
        Ok(())
    }
}
