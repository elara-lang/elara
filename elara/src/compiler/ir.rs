use crate::ast::BindingKind;

#[derive(Debug, Clone, PartialEq)]
pub enum ConstValue {
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
}

impl ConstValue {
    #[must_use]
    pub const fn is_truthy(&self) -> bool {
        !matches!(self, Self::Nil | Self::Bool(false))
    }

    #[must_use]
    pub const fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(value) => Some(*value),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Int(value) => Some(*value as f64),
            Self::Float(value) => Some(*value),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledBinding {
    pub name: String,
    pub kind: BindingKind,
    pub mutable: bool,
    pub register: Option<u8>,
    pub const_value: Option<ConstValue>,
    pub initialized_to_nil: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledFunction {
    pub name: String,
    pub bindings: Vec<CompiledBinding>,
    pub register_count: u8,
}

impl CompiledFunction {
    #[must_use]
    pub fn binding(&self, name: &str) -> Option<&CompiledBinding> {
        self.bindings.iter().find(|binding| binding.name == name)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledModule {
    pub bindings: Vec<CompiledBinding>,
    pub functions: Vec<CompiledFunction>,
    pub register_count: u8,
}

impl CompiledModule {
    #[must_use]
    pub fn binding(&self, name: &str) -> Option<&CompiledBinding> {
        self.bindings.iter().find(|binding| binding.name == name)
    }

    #[must_use]
    pub fn function(&self, name: &str) -> Option<&CompiledFunction> {
        self.functions.iter().find(|function| function.name == name)
    }
}
