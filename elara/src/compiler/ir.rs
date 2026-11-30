use std::collections::BTreeSet;

use crate::ast::{AssignOp, BindingKind, Span, TypeExpr};

use super::interface::ModuleInterface;

pub const MODULE_EXPORTS_REGISTER: u8 = 0;
pub const MODULE_FIRST_LOCAL_REGISTER: u8 = 1;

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
    pub scope_depth: u32,
    pub fresh_per_iteration: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeCheckBoundary {
    BindingInit,
    BindingAssign,
    PatternBinding,
    FunctionParam,
    FunctionReturn,
    StructField,
    EnumPayload,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledTypeCheck {
    pub boundary: TypeCheckBoundary,
    pub register: Option<u8>,
    pub annotation: TypeExpr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledExpr {
    pub span: Span,
    pub kind: CompiledExprKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CompiledExprKind {
    Literal(ConstValue),
    Local { name: String, register: Option<u8> },
    Const(ConstValue),
    Call,
    Field,
    Index,
    Array,
    Map,
    Tuple,
    Yield,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Truthiness {
    AlwaysFalsy,
    AlwaysTruthy,
    Dynamic,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CompiledBlockValue {
    Nil,
    Expr(CompiledExpr),
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledBranch {
    pub value: CompiledBlockValue,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CompiledElseBranch {
    Block(CompiledBranch),
    If(Box<CompiledIf>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledIf {
    pub condition: CompiledExpr,
    pub truthiness: Truthiness,
    pub then_branch: CompiledBranch,
    pub else_branch: Option<CompiledElseBranch>,
}

impl CompiledIf {
    #[must_use]
    pub const fn missing_else_yields_nil(&self) -> bool {
        self.else_branch.is_none()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledRangeBinding {
    pub name: String,
    pub register: Option<u8>,
    pub mutable: bool,
    pub fresh_per_iteration: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledIterableBinding {
    pub name: String,
    pub register: Option<u8>,
    pub mutable: bool,
    pub fresh_per_iteration: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CompiledIterableBindings {
    Single(Vec<CompiledIterableBinding>),
    KeyValue {
        key: Vec<CompiledIterableBinding>,
        value: Vec<CompiledIterableBinding>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum CompiledLoopKind {
    While {
        condition: CompiledExpr,
        truthiness: Truthiness,
    },
    Loop,
    Range {
        start: CompiledExpr,
        end: CompiledExpr,
        step: Option<CompiledExpr>,
        inclusive: bool,
        binding: CompiledRangeBinding,
    },
    Iterable {
        iterable: CompiledExpr,
        bindings: CompiledIterableBindings,
        checks_array_mutation: bool,
        checks_table_mutation: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledLoop {
    pub id: u32,
    pub parent: Option<u32>,
    pub kind: CompiledLoopKind,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopControlKind {
    Break,
    Continue,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledLoopControl {
    pub kind: LoopControlKind,
    pub target_loop: u32,
    pub span: Span,
    pub defer_order: Vec<u32>,
    pub close_register: Option<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledClose {
    pub first_register: Option<u8>,
    pub defer_order: Vec<u32>,
    pub span: Span,
    pub loop_id: Option<u32>,
    pub per_iteration: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CompiledDeferKind {
    Block { function: String, register: u8 },
    Close { name: String, register: Option<u8> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledDefer {
    pub id: u32,
    pub kind: CompiledDeferKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledReturn {
    pub value: Option<CompiledExpr>,
    pub span: Span,
    pub defer_order: Vec<u32>,
    pub close_register: Option<u8>,
    pub direct_call: bool,
    pub tail_call: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledPlace {
    pub kind: CompiledPlaceKind,
    pub checks_frozen_table: bool,
    pub checks_array_bounds: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CompiledPlaceKind {
    Binding {
        name: String,
        register: Option<u8>,
    },
    Index {
        object: CompiledExpr,
        index: CompiledExpr,
    },
    Field {
        object: CompiledExpr,
        name: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum AssignmentStep {
    EvaluateBase(CompiledExpr),
    EvaluateIndex(CompiledExpr),
    ReadPlace,
    EvaluateValue(CompiledExpr),
    ApplyCompound(AssignOp),
    CheckFrozenTable,
    CheckArrayBounds,
    WritePlace,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledAssignment {
    pub op: AssignOp,
    pub place: CompiledPlace,
    pub value: CompiledExpr,
    pub steps: Vec<AssignmentStep>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledArgument {
    pub expr: CompiledExpr,
    pub spread: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CallStep {
    EvaluateCallee,
    EvaluateArgument { index: usize, spread: bool },
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledCall {
    pub callee: CompiledExpr,
    pub arguments: Vec<CompiledArgument>,
    pub steps: Vec<CallStep>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PcallKind {
    Pcall,
    PcallArr,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledPcall {
    pub callee: Option<CompiledExpr>,
    pub arguments: Vec<CompiledArgument>,
    pub steps: Vec<CallStep>,
    pub kind: PcallKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledCapture {
    pub name: String,
    pub register: Option<u8>,
    pub mutable: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledFunction {
    pub name: String,
    pub method_type: Option<String>,
    pub fixed_params: u8,
    pub variadic: bool,
    pub captures: Vec<CompiledCapture>,
    pub bindings: Vec<CompiledBinding>,
    pub assignments: Vec<CompiledAssignment>,
    pub ifs: Vec<CompiledIf>,
    pub loops: Vec<CompiledLoop>,
    pub loop_controls: Vec<CompiledLoopControl>,
    pub defers: Vec<CompiledDefer>,
    pub returns: Vec<CompiledReturn>,
    pub closes: Vec<CompiledClose>,
    pub calls: Vec<CompiledCall>,
    pub pcalls: Vec<CompiledPcall>,
    pub type_checks: Vec<CompiledTypeCheck>,
    pub register_count: u8,
}

impl CompiledFunction {
    #[must_use]
    pub fn binding(&self, name: &str) -> Option<&CompiledBinding> {
        self.bindings.iter().find(|binding| binding.name == name)
    }

    #[must_use]
    pub fn has_defer(&self) -> bool {
        !self.defers.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum CompiledExportKind {
    Snapshot { register: Option<u8> },
    Const { value: ConstValue },
    Function,
    Type,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledExport {
    pub name: String,
    pub kind: CompiledExportKind,
    pub span: Span,
}

impl CompiledExport {
    #[must_use]
    pub fn inserts_runtime_value(&self) -> bool {
        !matches!(&self.kind, CompiledExportKind::Type)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompiledImportBindingKind {
    Namespace,
    Value,
    Type,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledImportBinding {
    pub local_name: String,
    pub export_name: Option<String>,
    pub kind: CompiledImportBindingKind,
    pub register: Option<u8>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledImport {
    pub key: String,
    pub specifier: String,
    pub bindings: Vec<CompiledImportBinding>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompiledModule {
    pub module_ast: Option<crate::ast::Module>,
    pub bindings: Vec<CompiledBinding>,
    pub functions: Vec<CompiledFunction>,
    pub assignments: Vec<CompiledAssignment>,
    pub ifs: Vec<CompiledIf>,
    pub loops: Vec<CompiledLoop>,
    pub loop_controls: Vec<CompiledLoopControl>,
    pub defers: Vec<CompiledDefer>,
    pub returns: Vec<CompiledReturn>,
    pub closes: Vec<CompiledClose>,
    pub calls: Vec<CompiledCall>,
    pub pcalls: Vec<CompiledPcall>,
    pub type_checks: Vec<CompiledTypeCheck>,
    pub register_count: u8,
    pub exports_register: u8,
    pub epilogue: CompiledReturn,
    pub hoisted_functions: BTreeSet<String>,
    pub hoisted_types: BTreeSet<String>,
    pub exports: Vec<CompiledExport>,
    pub imports: Vec<CompiledImport>,
    pub interface: ModuleInterface,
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

    #[must_use]
    pub fn export(&self, name: &str) -> Option<&CompiledExport> {
        self.exports.iter().find(|export| export.name == name)
    }

    pub fn runtime_exports(&self) -> impl Iterator<Item = &CompiledExport> {
        self.exports
            .iter()
            .filter(|export| export.inserts_runtime_value())
    }
}
