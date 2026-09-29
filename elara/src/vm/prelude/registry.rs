use crate::value::Value;

use super::super::error::RaisedError;
use super::super::module::{ModuleCache, ModuleError};

pub const PRELUDE_NAMES: &[&str] = &[
    "print", "type", "tostring", "tonumber", "int", "float", "bool", "assert", "panic", "pcall",
    "math", "string", "array", "table", "bit", "sys", "fiber", "gc",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreludeEntryKind {
    Function,
    SpecialForm,
    IntrinsicModule,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreludeEntry {
    pub name: &'static str,
    pub kind: PreludeEntryKind,
    pub min_args: usize,
    pub max_args: Option<usize>,
}

pub const PRELUDE_ENTRIES: &[PreludeEntry] = &[
    PreludeEntry {
        name: "print",
        kind: PreludeEntryKind::Function,
        min_args: 0,
        max_args: None,
    },
    PreludeEntry {
        name: "type",
        kind: PreludeEntryKind::Function,
        min_args: 1,
        max_args: Some(1),
    },
    PreludeEntry {
        name: "tostring",
        kind: PreludeEntryKind::Function,
        min_args: 1,
        max_args: Some(1),
    },
    PreludeEntry {
        name: "tonumber",
        kind: PreludeEntryKind::Function,
        min_args: 1,
        max_args: Some(2),
    },
    PreludeEntry {
        name: "int",
        kind: PreludeEntryKind::Function,
        min_args: 1,
        max_args: Some(1),
    },
    PreludeEntry {
        name: "float",
        kind: PreludeEntryKind::Function,
        min_args: 1,
        max_args: Some(1),
    },
    PreludeEntry {
        name: "bool",
        kind: PreludeEntryKind::Function,
        min_args: 1,
        max_args: Some(1),
    },
    PreludeEntry {
        name: "assert",
        kind: PreludeEntryKind::Function,
        min_args: 1,
        max_args: Some(2),
    },
    PreludeEntry {
        name: "panic",
        kind: PreludeEntryKind::Function,
        min_args: 1,
        max_args: Some(1),
    },
    PreludeEntry {
        name: "pcall",
        kind: PreludeEntryKind::SpecialForm,
        min_args: 1,
        max_args: None,
    },
    PreludeEntry {
        name: "math",
        kind: PreludeEntryKind::IntrinsicModule,
        min_args: 0,
        max_args: None,
    },
    PreludeEntry {
        name: "string",
        kind: PreludeEntryKind::IntrinsicModule,
        min_args: 0,
        max_args: None,
    },
    PreludeEntry {
        name: "array",
        kind: PreludeEntryKind::IntrinsicModule,
        min_args: 0,
        max_args: None,
    },
    PreludeEntry {
        name: "table",
        kind: PreludeEntryKind::IntrinsicModule,
        min_args: 0,
        max_args: None,
    },
    PreludeEntry {
        name: "bit",
        kind: PreludeEntryKind::IntrinsicModule,
        min_args: 0,
        max_args: None,
    },
    PreludeEntry {
        name: "sys",
        kind: PreludeEntryKind::IntrinsicModule,
        min_args: 0,
        max_args: None,
    },
    PreludeEntry {
        name: "fiber",
        kind: PreludeEntryKind::IntrinsicModule,
        min_args: 0,
        max_args: None,
    },
    PreludeEntry {
        name: "gc",
        kind: PreludeEntryKind::IntrinsicModule,
        min_args: 0,
        max_args: None,
    },
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PreludeBinding {
    Function(&'static str),
    SpecialForm(&'static str),
    IntrinsicModule(Value),
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PreludeRegistry;

impl PreludeRegistry {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    #[must_use]
    pub fn entry(&self, name: &str) -> Option<&'static PreludeEntry> {
        PRELUDE_ENTRIES.iter().find(|entry| entry.name == name)
    }

    pub fn entries(&self) -> impl Iterator<Item = &'static PreludeEntry> {
        PRELUDE_ENTRIES.iter()
    }

    pub fn names(&self) -> impl Iterator<Item = &'static str> {
        PRELUDE_NAMES.iter().copied()
    }

    pub fn check_arity(&self, name: &str, count: usize) -> Result<(), RaisedError> {
        let Some(entry) = self.entry(name) else {
            return Err(RaisedError::runtime(
                format!("Unknown prelude function '{name}'"),
                Value::NIL,
            ));
        };
        if entry.kind == PreludeEntryKind::IntrinsicModule {
            return Err(RaisedError::runtime(
                format!("'{name}' is not a callable prelude function"),
                Value::NIL,
            ));
        }
        let valid = count >= entry.min_args && entry.max_args.is_none_or(|max| count <= max);
        if valid {
            return Ok(());
        }
        let message = match entry.max_args {
            None => {
                let argument = if entry.min_args == 1 {
                    "argument"
                } else {
                    "arguments"
                };
                format!("{name} expects at least {} {argument}", entry.min_args)
            }
            Some(max) if entry.min_args == max => {
                let argument = if max == 1 { "argument" } else { "arguments" };
                format!("{name} expects {max} {argument}")
            }
            Some(max) => format!("{name} expects {} or {max} arguments", entry.min_args),
        };
        Err(RaisedError::runtime(message, Value::NIL))
    }

    pub fn resolve_binding(
        &self,
        name: &str,
        cache: &mut ModuleCache,
    ) -> Result<Option<PreludeBinding>, ModuleError> {
        let Some(entry) = self.entry(name) else {
            return Ok(None);
        };
        let binding = match entry.kind {
            PreludeEntryKind::Function => PreludeBinding::Function(entry.name),
            PreludeEntryKind::SpecialForm => PreludeBinding::SpecialForm(entry.name),
            PreludeEntryKind::IntrinsicModule => {
                PreludeBinding::IntrinsicModule(cache.intrinsic_module(entry.name)?)
            }
        };
        Ok(Some(binding))
    }
}
