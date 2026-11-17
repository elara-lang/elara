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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadFrame {
    pub search_root: String,
    pub rel_dir: String,
}

impl LoadFrame {
    #[must_use]
    pub fn entry(anchor: impl Into<String>) -> Self {
        Self {
            search_root: anchor.into(),
            rel_dir: String::new(),
        }
    }

    #[must_use]
    pub fn new(search_root: impl Into<String>, rel_dir: impl Into<String>) -> Self {
        Self {
            search_root: search_root.into(),
            rel_dir: rel_dir.into(),
        }
    }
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
pub fn parent_logical_key(key: &str) -> String {
    key.rsplit_once('/')
        .map_or_else(String::new, |(parent, _)| parent.to_string())
}

pub fn resolve_relative_specifier(
    frame: &LoadFrame,
    specifier: &str,
) -> Result<String, ModuleSpecifierError> {
    let traversal = || ModuleSpecifierError {
        status: ElaraStatus::ErrModule,
        message: format!("Module path traversal rejected: '{specifier}'"),
    };
    let mut segments: Vec<&str> = if frame.rel_dir.is_empty() {
        Vec::new()
    } else {
        frame
            .rel_dir
            .split('/')
            .filter(|segment| !segment.is_empty())
            .collect()
    };
    for segment in specifier.split('/') {
        match segment {
            "." => {}
            ".." => {
                if segments.pop().is_none() {
                    return Err(traversal());
                }
            }
            other => segments.push(other),
        }
    }
    if segments.is_empty() {
        return Err(traversal());
    }
    let joined = segments.join("/");
    let key = strip_module_suffix_once(&joined);
    if key.is_empty() {
        return Err(traversal());
    }
    Ok(key)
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

pub struct LoadedModule {
    pub source: ModuleSource,
    pub frame: Option<LoadFrame>,
}

pub trait ModuleLoader {
    fn load(&mut self, key: &str) -> Result<Option<ModuleSource>, CompileError>;

    fn load_with_frame(
        &mut self,
        key: &str,
        search_root: Option<&str>,
    ) -> Result<Option<LoadedModule>, CompileError> {
        let _ = search_root;
        Ok(self.load(key)?.map(|source| LoadedModule {
            source,
            frame: None,
        }))
    }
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
    entry_anchor: Option<String>,
    frames: Vec<LoadFrame>,
}

impl<'a> ModuleResolver<'a> {
    pub(super) fn new(loader: Option<&'a mut dyn ModuleLoader>) -> Self {
        Self::with_frame(loader, None)
    }

    pub(super) fn with_frame(
        loader: Option<&'a mut dyn ModuleLoader>,
        frame: Option<LoadFrame>,
    ) -> Self {
        let entry_anchor = frame.as_ref().map(|frame| frame.search_root.clone());
        let frames = frame.into_iter().collect();
        Self {
            loader,
            cache: BTreeMap::new(),
            loading: Vec::new(),
            entry_anchor,
            frames,
        }
    }

    pub(super) fn resolve(
        &mut self,
        specifier: &str,
        span: Span,
    ) -> Result<(String, ModuleInterface), CompileError> {
        let (key, search_root) = match classify_module_specifier(specifier) {
            Ok(ModuleSpecifier::Logical(key)) => (key, None),
            Ok(ModuleSpecifier::Relative(specifier)) => {
                let Some(frame) = self.frames.last().cloned() else {
                    return Err(CompileError::at(
                        ElaraStatus::ErrModule,
                        "Relative import requires a file anchor",
                        span,
                    ));
                };
                let key = resolve_relative_specifier(&frame, &specifier)
                    .map_err(|error| CompileError::at(error.status, error.message, span))?;
                (key, Some(frame.search_root))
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
        let loaded = match &mut self.loader {
            Some(loader) => loader.load_with_frame(&key, search_root.as_deref())?,
            None => None,
        };
        let Some(loaded) = loaded else {
            return Err(CompileError::at(
                ElaraStatus::ErrModule,
                format!("Module not found: '{key}'"),
                span,
            ));
        };
        let interface = match loaded.source {
            ModuleSource::Native => ModuleInterface::native(),
            ModuleSource::Bytecode(interface) => interface,
            ModuleSource::Source(source) => {
                let child_frame = loaded.frame.or_else(|| {
                    self.entry_anchor
                        .as_ref()
                        .map(|anchor| LoadFrame::new(anchor.clone(), parent_logical_key(&key)))
                });
                let pushed = child_frame.is_some();
                if let Some(frame) = child_frame {
                    self.frames.push(frame);
                }
                self.loading.push(key.clone());
                let result = super::compile_source_internal(&source, self);
                self.loading.pop();
                if pushed {
                    self.frames.pop();
                }
                result?.interface
            }
        };
        self.cache.insert(key.clone(), interface.clone());
        Ok((key, interface))
    }
}
