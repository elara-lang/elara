use std::collections::BTreeMap;

use crate::ast::Span;
use crate::lexer::{ELARA_MAX_IDENT_LEN, Lexer, TokenKind};
use crate::status::ElaraStatus;

use super::CompileError;
use super::interface::ModuleInterface;

pub const INTRINSIC_MODULE_NAMES: &[&str] = &[
    "math", "string", "array", "table", "bit", "sys", "fiber", "gc",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleSpecifierError {
    pub status: ElaraStatus,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModuleSpecifier {
    Logical(String),
    Relative(String),
}

#[must_use]
pub fn strip_module_suffix_once(specifier: &str) -> String {
    if let Some(stripped) = specifier.strip_suffix(".elac") {
        stripped.to_string()
    } else if let Some(stripped) = specifier.strip_suffix(".ela") {
        stripped.to_string()
    } else {
        specifier.to_string()
    }
}

pub fn classify_module_specifier(specifier: &str) -> Result<ModuleSpecifier, ModuleSpecifierError> {
    let relative = specifier.starts_with("./") || specifier.starts_with("../");
    if specifier.is_empty() || specifier.contains('\\') {
        return Err(ModuleSpecifierError {
            status: ElaraStatus::ErrModule,
            message: "Module path traversal rejected".to_string(),
        });
    }
    if relative {
        if specifier.split('/').any(str::is_empty) {
            return Err(ModuleSpecifierError {
                status: ElaraStatus::ErrModule,
                message: "Module path traversal rejected".to_string(),
            });
        }
    } else if specifier
        .split('/')
        .any(|segment| segment == "." || segment == "..")
    {
        return Err(ModuleSpecifierError {
            status: ElaraStatus::ErrModule,
            message: "Module path traversal rejected".to_string(),
        });
    }
    if specifier.starts_with('/') {
        return Err(ModuleSpecifierError {
            status: ElaraStatus::ErrModule,
            message: format!("Module path is absolute: '{specifier}'"),
        });
    }
    if specifier.contains('\0') {
        return Err(ModuleSpecifierError {
            status: ElaraStatus::ErrModule,
            message: "Invalid module specifier".to_string(),
        });
    }
    if relative {
        return Ok(ModuleSpecifier::Relative(specifier.to_string()));
    }
    Ok(ModuleSpecifier::Logical(strip_module_suffix_once(
        specifier,
    )))
}

#[must_use]
pub fn normalize_module_key(specifier: &str) -> String {
    strip_module_suffix_once(specifier)
}

#[must_use]
pub fn is_intrinsic_module(key: &str) -> bool {
    INTRINSIC_MODULE_NAMES.contains(&key)
}

#[must_use]
pub fn is_valid_identifier(name: &str) -> bool {
    if name.is_empty() || name.len() > ELARA_MAX_IDENT_LEN {
        return false;
    }
    let mut lexer = Lexer::new(name);
    let token = lexer.next_token();
    token.kind == TokenKind::Ident
        && token.lexeme == name
        && lexer.next_token().kind == TokenKind::Eof
}

#[must_use]
pub fn infer_import_alias(specifier: &str) -> Option<String> {
    let stripped = specifier
        .strip_suffix(".elac")
        .or_else(|| specifier.strip_suffix(".ela"))
        .unwrap_or(specifier);
    let segment = stripped.rsplit('/').next().unwrap_or(stripped);
    is_valid_identifier(segment).then(|| segment.to_string())
}

#[derive(Debug, Clone, PartialEq)]
pub enum ModuleSource {
    Source(String),
    Bytecode(ModuleInterface),
    Native,
}

pub trait ModuleLoader {
    fn load(&mut self, key: &str) -> Result<Option<ModuleSource>, CompileError>;
}

#[derive(Debug, Default)]
pub struct MemoryModuleLoader {
    pub modules: BTreeMap<String, ModuleSource>,
}

impl MemoryModuleLoader {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, key: impl AsRef<str>, source: ModuleSource) -> &mut Self {
        let key = normalize_module_key(key.as_ref());
        self.modules.insert(key, source);
        self
    }

    pub fn insert_source(&mut self, key: impl AsRef<str>, source: impl Into<String>) -> &mut Self {
        self.insert(key, ModuleSource::Source(source.into()))
    }

    pub fn insert_bytecode(
        &mut self,
        key: impl AsRef<str>,
        interface: ModuleInterface,
    ) -> &mut Self {
        self.insert(key, ModuleSource::Bytecode(interface))
    }

    pub fn insert_native(&mut self, key: impl AsRef<str>) -> &mut Self {
        self.insert(key, ModuleSource::Native)
    }
}

impl ModuleLoader for MemoryModuleLoader {
    fn load(&mut self, key: &str) -> Result<Option<ModuleSource>, CompileError> {
        Ok(self.modules.get(key).cloned())
    }
}

pub(super) struct ModuleResolver<'a> {
    loader: Option<&'a mut dyn ModuleLoader>,
    cache: BTreeMap<String, ModuleInterface>,
    loading: Vec<String>,
}

impl<'a> ModuleResolver<'a> {
    pub(super) fn new(loader: Option<&'a mut dyn ModuleLoader>) -> Self {
        Self {
            loader,
            cache: BTreeMap::new(),
            loading: Vec::new(),
        }
    }

    pub(super) fn resolve(
        &mut self,
        specifier: &str,
        span: Span,
    ) -> Result<(String, ModuleInterface), CompileError> {
        let key = match classify_module_specifier(specifier) {
            Ok(ModuleSpecifier::Logical(key)) => key,
            Ok(ModuleSpecifier::Relative(_)) => {
                return Err(CompileError::at(
                    ElaraStatus::ErrModule,
                    "Relative import requires a file anchor",
                    span,
                ));
            }
            Err(error) => {
                return Err(CompileError::at(error.status, error.message, span));
            }
        };
        if let Some(interface) = self.cache.get(&key) {
            return Ok((key, interface.clone()));
        }
        if is_intrinsic_module(&key) {
            let interface = ModuleInterface::intrinsic();
            self.cache.insert(key.clone(), interface.clone());
            return Ok((key, interface));
        }
        if self.loading.iter().any(|loading| loading == &key) {
            return Err(CompileError::at(
                ElaraStatus::ErrModule,
                format!("Circular module dependency detected: '{key}'"),
                span,
            ));
        }
        let source = match &mut self.loader {
            Some(loader) => loader.load(&key)?,
            None => None,
        };
        let Some(source) = source else {
            return Err(CompileError::at(
                ElaraStatus::ErrModule,
                format!("Module not found: '{key}'"),
                span,
            ));
        };
        let interface = match source {
            ModuleSource::Native => ModuleInterface::native(),
            ModuleSource::Bytecode(interface) => interface,
            ModuleSource::Source(source) => {
                self.loading.push(key.clone());
                let result = super::compile_source_internal(&source, self);
                self.loading.pop();
                result?.interface
            }
        };
        self.cache.insert(key.clone(), interface.clone());
        Ok((key, interface))
    }
}
