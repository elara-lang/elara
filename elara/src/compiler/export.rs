use crate::ast::{BindingKind, ExportItem, ExportStmt, ExportedName, Span, VarDecl};
use crate::status::ElaraStatus;

use super::stmt::collect_pattern_names;
use super::{
    CompileError, CompiledExport, CompiledExportKind, Compiler, ScopeOwner, Symbol, SymbolKind,
};

impl Compiler {
    pub(super) fn analyze_export(&mut self, export: &ExportStmt) -> Result<(), CompileError> {
        match &export.item {
            ExportItem::Type(decl) => {
                self.record_export(decl.name.clone(), CompiledExportKind::Type, decl.span)
            }
            ExportItem::Fn(decl) => {
                self.analyze_function_declaration(decl)?;
                self.record_export(decl.name.clone(), CompiledExportKind::Function, decl.span)
            }
            ExportItem::Var(var) => self.analyze_export_var(var),
            ExportItem::Names(names) => {
                for name in names {
                    self.analyze_export_name(name)?;
                }
                Ok(())
            }
        }
    }

    fn analyze_export_var(&mut self, var: &VarDecl) -> Result<(), CompileError> {
        let mut names = Vec::new();
        collect_pattern_names(&var.pattern, &mut names);
        if var.kind == BindingKind::Var {
            let (name, span) = names
                .into_iter()
                .next()
                .unwrap_or_else(|| ("_".to_string(), var.span));
            return Err(CompileError::syntax(
                format!("Cannot export mutable binding '{name}'"),
                span,
            ));
        }
        self.analyze_var_decl(var)?;
        for (name, span) in names {
            let symbol = self.module_symbol(&name).ok_or_else(|| {
                CompileError::syntax(format!("Undeclared identifier '{name}'"), span)
            })?;
            let kind = self.export_kind_for_symbol(&name, &symbol, span)?;
            self.record_export(name, kind, span)?;
        }
        Ok(())
    }

    fn analyze_export_name(&mut self, export_name: &ExportedName) -> Result<(), CompileError> {
        let name = &export_name.name;
        if let Some(symbol) = self.module_symbol(name) {
            let kind = self.export_kind_for_symbol(name, &symbol, export_name.span)?;
            return self.record_export(name.clone(), kind, export_name.span);
        }
        if self.types.contains(name) {
            return Err(CompileError::syntax(
                format!("Cannot export type '{name}' in a name list; use 'export type'"),
                export_name.span,
            ));
        }
        Err(CompileError::at(
            ElaraStatus::ErrType,
            format!("Unknown binding '{name}'"),
            export_name.span,
        ))
    }

    fn export_kind_for_symbol(
        &self,
        name: &str,
        symbol: &Symbol,
        span: Span,
    ) -> Result<CompiledExportKind, CompileError> {
        match symbol.kind {
            SymbolKind::Let => Ok(CompiledExportKind::Snapshot {
                register: symbol.register,
            }),
            SymbolKind::Const => match symbol.const_value.clone() {
                Some(value) => Ok(CompiledExportKind::Const { value }),
                None => Err(CompileError::syntax(
                    "const initializer must be a compile-time constant",
                    span,
                )),
            },
            SymbolKind::Function => Ok(CompiledExportKind::Function),
            SymbolKind::Var => Err(CompileError::syntax(
                format!("Cannot export mutable binding '{name}'"),
                span,
            )),
            SymbolKind::Prelude => Err(CompileError::at(
                ElaraStatus::ErrType,
                format!("Unknown binding '{name}'"),
                span,
            )),
        }
    }

    fn module_symbol(&self, name: &str) -> Option<Symbol> {
        self.scopes
            .iter()
            .rev()
            .filter(|scope| scope.owner == ScopeOwner::Module)
            .find_map(|scope| scope.bindings.get(name).cloned())
    }

    fn record_export(
        &mut self,
        name: String,
        kind: CompiledExportKind,
        span: Span,
    ) -> Result<(), CompileError> {
        if !self.exported_names.insert(name.clone()) {
            return Err(CompileError::at(
                ElaraStatus::ErrType,
                format!("Duplicate export '{name}'"),
                span,
            ));
        }
        self.module_exports
            .push(CompiledExport { name, kind, span });
        Ok(())
    }
}
