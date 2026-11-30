use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{ExportItem, FnBody, FnParams, Module, Span, StmtKind, TypeExpr};
use crate::status::ElaraStatus;
use crate::types::decl::{ModuleTypes, TypeDeclKind, is_builtin_type};
use crate::types::info::TypeTag;
use crate::types::resolve_module_with_imports;
use crate::types::static_type::{StaticType, resolve_annotation};

pub mod bytecode;
mod callable;
mod closure;
mod codegen;
mod codegen_expr;
mod codegen_match;
mod codegen_module;
mod codegen_program;
mod defer;
mod destructure;
mod disasm;
mod error;
mod export;
mod expr;
mod exprdesc;
mod folding;
mod if_expr;
mod import;
mod import_scan;
mod interface;
mod ir;
mod iterable;
mod loader;
mod loops;
mod matcher;
mod methods;
mod opcode;
mod pattern_validate;
mod pcall;
mod place;
mod proto;
mod range;
mod returns;
mod stmt;
mod tailcall;
mod variadics;

pub use callable::{
    CallError, CallInvoker, check_arity, check_call_arguments, check_parameters,
    check_return_value, dispatch_call, is_callable_value,
};
pub use closure::{CellId, CellStore, ClosureCapture, ClosureError, ClosureValue};
pub use codegen::{emit_control_flow_function, emit_control_flow_module};
pub use codegen_expr::{
    emit_call_sequence, emit_expr_sequence, emit_function_sequences, emit_pcall_sequence,
};
pub use codegen_match::emit_match_sequence;
pub use codegen_module::emit_module_sequence;
pub use defer::{DeferEntry, DeferFailure, DeferInvoker, DeferRuntime, DeferStack};
pub use destructure::{
    MatchAllocator, PatternBindError, bind_declaration, bind_destructuring,
    bind_destructuring_with_allocator, bind_destructuring_with_types, bind_patterns,
    match_pattern_bindings, match_pattern_bindings_with_allocator,
};
pub use disasm::{disassemble_instruction, disassemble_proto, format_proto_tree};
pub use error::CompileError;
pub use exprdesc::{
    ExprDesc, ExprKind, RK_CONST_BIT, RK_MAX_CONSTANT, RkOperand, concat_jump_list,
    decode_small_int, emit_jump, encode_small_int, invert_condition, patch_jump_list_to,
    patch_jump_list_to_here, select_rk,
};
pub use folding::fold_constant_expr;
pub use interface::{ModuleInterface, ModuleValueKind};
pub use ir::{
    AssignmentStep, CallStep, CompiledArgument, CompiledAssignment, CompiledBinding,
    CompiledBlockValue, CompiledBranch, CompiledCall, CompiledCapture, CompiledClose,
    CompiledDefer, CompiledDeferKind, CompiledElseBranch, CompiledExport, CompiledExportKind,
    CompiledExpr, CompiledExprKind, CompiledFunction, CompiledIf, CompiledImport,
    CompiledImportBinding, CompiledImportBindingKind, CompiledIterableBinding,
    CompiledIterableBindings, CompiledLoop, CompiledLoopControl, CompiledLoopKind, CompiledModule,
    CompiledPcall, CompiledPlace, CompiledPlaceKind, CompiledRangeBinding, CompiledReturn,
    CompiledTypeCheck, ConstValue, LoopControlKind, MODULE_EXPORTS_REGISTER,
    MODULE_FIRST_LOCAL_REGISTER, PcallKind, Truthiness, TypeCheckBoundary,
};
pub use iterable::{IterableError, IterableItem, IterableIterator, IterableValue};
pub use loader::{
    INTRINSIC_MODULE_NAMES, LoadFrame, LoadedModule, MemoryModuleLoader, ModuleLoader,
    ModuleSource, ModuleSpecifier, ModuleSpecifierError, classify_module_specifier,
    infer_import_alias, is_intrinsic_module, is_valid_identifier, normalize_module_key,
    parent_logical_key, resolve_relative_specifier, strip_module_suffix_once,
};
pub use matcher::{
    MatchArm, MatchRuntimeError, MatchSuccess, evaluate_match, evaluate_match_with_allocator,
};
pub use methods::{ARRAY_METHODS, MethodError, ResolvedMethod, resolve_method};
pub use opcode::*;
pub use pattern_validate::validate_pattern;
pub use pcall::{PcallContext, PcallInvoker, protected_call};
pub use place::{PlaceError, check_array_write_index, check_table_write_target};
pub use proto::{
    ELARA_MAX_CONSTANTS, ELARA_MAX_LOCALS, ELARA_MAX_REGISTERS, ELARA_MAX_UPVALUES, LineRun,
    ObjProto, PROTO_FLAG_METHOD, PROTO_FLAG_MODULE, ProtoBuilder, ProtoContext, UpvalDesc,
};
pub use range::{RangeError, RangeIterator, RangeNumber};
pub use tailcall::{TailCallError, TailCallRuntime, TraceEntry};
pub use variadics::{
    collect_variadic_rest, construct_array, construct_tuple, expand_spread_values,
};

const PRELUDE_NAMES: &[&str] = &[
    "print", "type", "tostring", "tonumber", "int", "float", "bool", "assert", "panic", "pcall",
    "math", "string", "array", "table", "bit", "sys", "fiber", "gc",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SymbolKind {
    Let,
    Var,
    Const,
    Function,
    Prelude,
}

#[derive(Debug, Clone)]
pub(super) struct Symbol {
    pub(super) kind: SymbolKind,
    pub(super) register: Option<u8>,
    pub(super) const_value: Option<ConstValue>,
    pub(super) annotation: Option<TypeExpr>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ScopeOwner {
    Prelude,
    Module,
    Function(usize),
}

#[derive(Debug)]
pub(super) struct Scope {
    pub(super) bindings: BTreeMap<String, Symbol>,
    pub(super) saved_register: u8,
    pub(super) defers: Vec<u32>,
    pub(super) owner: ScopeOwner,
}

pub(super) struct Compiler {
    pub(super) types: ModuleTypes,
    pub(super) scopes: Vec<Scope>,
    pub(super) pending: Vec<Vec<String>>,
    pub(super) module_bindings: Vec<CompiledBinding>,
    pub(super) module_assignments: Vec<CompiledAssignment>,
    pub(super) module_ifs: Vec<CompiledIf>,
    pub(super) module_loops: Vec<CompiledLoop>,
    pub(super) module_loop_controls: Vec<CompiledLoopControl>,
    pub(super) module_defers: Vec<CompiledDefer>,
    pub(super) module_returns: Vec<CompiledReturn>,
    pub(super) module_closes: Vec<CompiledClose>,
    pub(super) module_calls: Vec<CompiledCall>,
    pub(super) module_pcalls: Vec<CompiledPcall>,
    pub(super) module_type_checks: Vec<CompiledTypeCheck>,
    pub(super) module_hoisted_functions: BTreeSet<String>,
    pub(super) module_exports: Vec<CompiledExport>,
    pub(super) module_imports: Vec<CompiledImport>,
    pub(super) exported_names: BTreeSet<String>,
    pub(super) functions: Vec<CompiledFunction>,
    pub(super) current_function: Option<usize>,
    pub(super) current_function_scope: Option<usize>,
    pub(super) current_method: Option<String>,
    pub(super) current_return_annotation: Option<TypeExpr>,
    pub(super) loop_stack: Vec<u32>,
    pub(super) loop_scope_stack: Vec<usize>,
    pub(super) next_loop_id: u32,
    pub(super) next_defer_id: u32,
    pub(super) next_register: u8,
    pub(super) register_high_water: u8,
}

pub fn compile_module(module: &Module) -> Result<CompiledModule, CompileError> {
    let mut resolver = loader::ModuleResolver::new(None);
    compile_module_internal(module, &mut resolver)
}

pub fn compile_module_with_loader(
    module: &Module,
    loader: &mut dyn ModuleLoader,
) -> Result<CompiledModule, CompileError> {
    let mut resolver = loader::ModuleResolver::new(Some(loader));
    compile_module_internal(module, &mut resolver)
}

pub fn compile_source_with_loader(
    source: &str,
    loader: &mut dyn ModuleLoader,
) -> Result<CompiledModule, CompileError> {
    compile_source_with_loader_frame(source, loader, None)
}

pub fn compile_source_with_loader_frame(
    source: &str,
    loader: &mut dyn ModuleLoader,
    frame: Option<loader::LoadFrame>,
) -> Result<CompiledModule, CompileError> {
    let mut resolver = loader::ModuleResolver::with_frame(Some(loader), frame);
    compile_source_internal(source, &mut resolver)
}

fn compile_source_internal(
    source: &str,
    resolver: &mut loader::ModuleResolver<'_>,
) -> Result<CompiledModule, CompileError> {
    let known = import::pre_scan_imported_types(source, resolver)?;
    let module =
        crate::parser::parse_module_with_types(source, &known).map_err(|error| CompileError {
            status: error.status,
            message: error.message,
            line: error.line,
            column: error.column,
        })?;
    compile_module_internal(&module, resolver)
}

fn compile_module_internal(
    module: &Module,
    resolver: &mut loader::ModuleResolver<'_>,
) -> Result<CompiledModule, CompileError> {
    let prepared = import::prepare_imports(module, resolver)?;
    let module_types =
        resolve_module_with_imports(module, &prepared.imported_types).map_err(|error| {
            CompileError {
                status: error.status,
                message: error.message,
                line: error.line,
                column: error.column,
            }
        })?;
    crate::types::check_module(module, &module_types).map_err(|error| CompileError {
        status: error.status,
        message: error.message,
        line: error.line,
        column: error.column,
    })?;
    let mut compiler = Compiler::new(module_types);
    compiler.scopes.push(prelude_scope());
    compiler.push_scope();
    compiler.install_imports(&prepared.imports)?;
    compiler.hoist_functions(module)?;
    compiler.collect_methods(module)?;
    for statement in &module.statements {
        compiler.analyze_statement(statement)?;
    }
    let defer_order = compiler.collect_defers_for_exit(1);
    let close_register = compiler.first_register_for_defers(&defer_order);
    compiler.pop_scope();
    compiler.scopes.pop();
    let hoisted_types = local_hoisted_types(module);
    let interface = interface::build_module_interface(&compiler.module_exports, &compiler.types);
    let epilogue = CompiledReturn {
        value: Some(CompiledExpr {
            span: module.span,
            kind: CompiledExprKind::Local {
                name: "<exports>".to_string(),
                register: Some(MODULE_EXPORTS_REGISTER),
            },
        }),
        span: module.span,
        defer_order,
        close_register,
        direct_call: false,
        tail_call: false,
    };
    Ok(CompiledModule {
        module_ast: Some(module.clone()),
        bindings: compiler.module_bindings,
        functions: compiler.functions,
        assignments: compiler.module_assignments,
        ifs: compiler.module_ifs,
        loops: compiler.module_loops,
        loop_controls: compiler.module_loop_controls,
        defers: compiler.module_defers,
        returns: compiler.module_returns,
        closes: compiler.module_closes,
        calls: compiler.module_calls,
        pcalls: compiler.module_pcalls,
        type_checks: compiler.module_type_checks,
        register_count: compiler.register_high_water,
        exports_register: MODULE_EXPORTS_REGISTER,
        epilogue,
        hoisted_functions: compiler.module_hoisted_functions,
        hoisted_types,
        exports: compiler.module_exports,
        imports: compiler.module_imports,
        interface,
    })
}

fn local_hoisted_types(module: &Module) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for statement in &module.statements {
        match &statement.kind {
            StmtKind::Type(declaration) => {
                names.insert(declaration.name.clone());
            }
            StmtKind::Export(export) => {
                if let ExportItem::Type(declaration) = &export.item {
                    names.insert(declaration.name.clone());
                }
            }
            _ => {}
        }
    }
    names
}

impl Compiler {
    fn new(types: ModuleTypes) -> Self {
        Self {
            types,
            scopes: Vec::new(),
            pending: Vec::new(),
            module_bindings: Vec::new(),
            module_assignments: Vec::new(),
            module_ifs: Vec::new(),
            module_loops: Vec::new(),
            module_loop_controls: Vec::new(),
            module_defers: Vec::new(),
            module_returns: Vec::new(),
            module_closes: Vec::new(),
            module_calls: Vec::new(),
            module_pcalls: Vec::new(),
            module_type_checks: Vec::new(),
            module_hoisted_functions: BTreeSet::new(),
            module_exports: Vec::new(),
            module_imports: Vec::new(),
            exported_names: BTreeSet::new(),
            functions: Vec::new(),
            current_function: None,
            current_function_scope: None,
            current_method: None,
            current_return_annotation: None,
            loop_stack: Vec::new(),
            loop_scope_stack: Vec::new(),
            next_loop_id: 0,
            next_defer_id: 0,
            next_register: MODULE_FIRST_LOCAL_REGISTER,
            register_high_water: MODULE_FIRST_LOCAL_REGISTER,
        }
    }

    pub(super) fn at_module_top_level(&self) -> bool {
        self.current_function.is_none() && self.scopes.len() == 2
    }

    fn hoist_functions(&mut self, module: &Module) -> Result<(), CompileError> {
        for statement in &module.statements {
            let declaration = match &statement.kind {
                StmtKind::Fn(decl) if decl.method_type.is_none() => Some(decl.as_ref()),
                StmtKind::Export(export) => match &export.item {
                    ExportItem::Fn(decl) if decl.method_type.is_none() => Some(decl.as_ref()),
                    _ => None,
                },
                _ => None,
            };
            if let Some(decl) = declaration {
                if self.current_scope_contains(&decl.name) {
                    return Err(CompileError::syntax(
                        format!("Duplicate binding '{}' in this scope", decl.name),
                        decl.span,
                    ));
                }
                self.insert_symbol_current(
                    decl.name.clone(),
                    Symbol {
                        kind: SymbolKind::Function,
                        register: None,
                        const_value: None,
                        annotation: None,
                    },
                );
                self.module_hoisted_functions.insert(decl.name.clone());
            }
        }
        Ok(())
    }

    fn collect_methods(&mut self, module: &Module) -> Result<(), CompileError> {
        let mut seen = BTreeSet::new();
        for statement in &module.statements {
            let declaration = match &statement.kind {
                StmtKind::Fn(decl) => Some(decl.as_ref()),
                StmtKind::Export(export) => match &export.item {
                    ExportItem::Fn(decl) => Some(decl.as_ref()),
                    _ => None,
                },
                _ => None,
            };
            let Some(decl) = declaration else {
                continue;
            };
            let Some(method_type) = &decl.method_type else {
                continue;
            };
            self.validate_method_type(method_type, decl.span)?;
            if !seen.insert((method_type.clone(), decl.name.clone())) {
                return Err(CompileError::at(
                    ElaraStatus::ErrType,
                    format!("Duplicate method '{}' on type '{}'", decl.name, method_type),
                    decl.span,
                ));
            }
        }
        Ok(())
    }

    fn validate_method_type(&self, type_name: &str, span: Span) -> Result<(), CompileError> {
        match self.types.get(type_name) {
            Some(declaration) => match &declaration.kind {
                TypeDeclKind::Struct(_) | TypeDeclKind::Enum(_) => Ok(()),
                TypeDeclKind::Alias(_) => Err(CompileError::at(
                    ElaraStatus::ErrType,
                    format!("{type_name} is not a struct or enum"),
                    span,
                )),
            },
            None if is_builtin_type(type_name) => Err(CompileError::at(
                ElaraStatus::ErrType,
                format!("{type_name} is not a struct or enum"),
                span,
            )),
            None => Err(CompileError::at(
                ElaraStatus::ErrType,
                format!("Unknown type '{type_name}'"),
                span,
            )),
        }
    }

    pub(super) fn push_scope(&mut self) {
        let owner = match self.current_function {
            Some(index) => ScopeOwner::Function(index),
            None => ScopeOwner::Module,
        };
        self.scopes.push(Scope {
            bindings: BTreeMap::new(),
            saved_register: self.next_register,
            defers: Vec::new(),
            owner,
        });
    }

    pub(super) fn pop_scope(&mut self) {
        if let Some(scope) = self.scopes.pop() {
            self.next_register = scope.saved_register;
        }
    }

    pub(super) fn current_scope_depth(&self) -> u32 {
        self.scopes.len() as u32
    }

    pub(super) fn current_scope_contains(&self, name: &str) -> bool {
        self.scopes
            .last()
            .is_some_and(|scope| scope.bindings.contains_key(name))
    }

    pub(super) fn insert_symbol_current(&mut self, name: String, symbol: Symbol) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.bindings.insert(name, symbol);
        }
    }

    pub(super) fn lookup_symbol(&self, name: &str) -> Option<Symbol> {
        self.lookup_symbol_with_owner(name)
            .map(|(symbol, _)| symbol)
    }

    fn lookup_symbol_with_owner(&self, name: &str) -> Option<(Symbol, ScopeOwner)> {
        for scope in self.scopes.iter().rev() {
            if let Some(symbol) = scope.bindings.get(name) {
                return Some((symbol.clone(), scope.owner));
            }
        }
        None
    }

    pub(super) fn record_capture(&mut self, name: &str) {
        let Some(current) = self.current_function else {
            return;
        };
        let Some((symbol, owner)) = self.lookup_symbol_with_owner(name) else {
            return;
        };
        if !matches!(symbol.kind, SymbolKind::Let | SymbolKind::Var) {
            return;
        }
        let captured = match owner {
            ScopeOwner::Prelude => false,
            ScopeOwner::Module => true,
            ScopeOwner::Function(index) => index != current,
        };
        if !captured {
            return;
        }
        let captures = &mut self.functions[current].captures;
        if !captures.iter().any(|capture| capture.name == name) {
            captures.push(CompiledCapture {
                name: name.to_string(),
                register: symbol.register,
                mutable: symbol.kind == SymbolKind::Var,
            });
        }
    }

    pub(super) fn is_pending(&self, name: &str) -> bool {
        self.pending
            .iter()
            .any(|declaration| declaration.iter().any(|pending| pending == name))
    }

    pub(super) fn resolve_identifier(
        &self,
        name: &str,
        span: Span,
    ) -> Result<Symbol, CompileError> {
        if let Some(symbol) = self.lookup_symbol(name) {
            return Ok(symbol);
        }
        if self.is_pending(name) {
            return Err(CompileError::syntax(
                "Cannot read local variable in its own initializer",
                span,
            ));
        }
        Err(CompileError::syntax(
            format!("Undeclared identifier '{name}'"),
            span,
        ))
    }

    pub(super) fn allocate_register(&mut self, span: Span) -> Result<u8, CompileError> {
        if self.next_register == 255 {
            return Err(CompileError::syntax(
                "Register limit exceeded (max 255)",
                span,
            ));
        }
        let register = self.next_register;
        self.next_register += 1;
        self.register_high_water = self.register_high_water.max(self.next_register);
        Ok(register)
    }

    pub(super) fn allocate_local(&mut self, span: Span) -> Result<u8, CompileError> {
        let owner = match self.current_function {
            Some(index) => ScopeOwner::Function(index),
            None => ScopeOwner::Module,
        };
        let active = self
            .scopes
            .iter()
            .filter(|scope| scope.owner == owner)
            .map(|scope| {
                scope
                    .bindings
                    .values()
                    .filter(|symbol| symbol.register.is_some())
                    .count()
            })
            .sum::<usize>();
        if active >= ELARA_MAX_LOCALS {
            return Err(CompileError::syntax("Too many locals (max 200)", span));
        }
        self.allocate_register(span)
    }

    pub(super) fn record_binding(&mut self, binding: CompiledBinding) {
        if let Some(index) = self.current_function {
            self.functions[index].bindings.push(binding);
        } else {
            self.module_bindings.push(binding);
        }
    }

    pub(super) fn record_assignment(&mut self, assignment: CompiledAssignment) {
        if let Some(index) = self.current_function {
            self.functions[index].assignments.push(assignment);
        } else {
            self.module_assignments.push(assignment);
        }
    }

    pub(super) fn record_if(&mut self, compiled: CompiledIf) {
        if let Some(index) = self.current_function {
            self.functions[index].ifs.push(compiled);
        } else {
            self.module_ifs.push(compiled);
        }
    }

    pub(super) fn record_loop(&mut self, compiled: CompiledLoop) {
        if let Some(index) = self.current_function {
            self.functions[index].loops.push(compiled);
        } else {
            self.module_loops.push(compiled);
        }
    }

    pub(super) fn record_loop_control(&mut self, control: CompiledLoopControl) {
        if let Some(index) = self.current_function {
            self.functions[index].loop_controls.push(control);
        } else {
            self.module_loop_controls.push(control);
        }
    }

    pub(super) fn record_defer(&mut self, defer: CompiledDefer) {
        if let Some(index) = self.current_function {
            self.functions[index].defers.push(defer);
        } else {
            self.module_defers.push(defer);
        }
    }

    pub(super) fn record_return(&mut self, return_stmt: CompiledReturn) {
        if let Some(index) = self.current_function {
            self.functions[index].returns.push(return_stmt);
        } else {
            self.module_returns.push(return_stmt);
        }
    }

    pub(super) fn record_close(&mut self, close: CompiledClose) {
        if let Some(index) = self.current_function {
            self.functions[index].closes.push(close);
        } else {
            self.module_closes.push(close);
        }
    }

    pub(super) fn record_call(&mut self, call: CompiledCall) {
        if let Some(index) = self.current_function {
            self.functions[index].calls.push(call);
        } else {
            self.module_calls.push(call);
        }
    }

    pub(super) fn record_pcall(&mut self, pcall: CompiledPcall) {
        if let Some(index) = self.current_function {
            self.functions[index].pcalls.push(pcall);
        } else {
            self.module_pcalls.push(pcall);
        }
    }

    pub(super) fn record_type_check(&mut self, check: CompiledTypeCheck) {
        if let Some(index) = self.current_function {
            self.functions[index].type_checks.push(check);
        } else {
            self.module_type_checks.push(check);
        }
    }

    pub(super) fn compile_function(
        &mut self,
        name: &str,
        params: &FnParams,
        body: &FnBody,
        method_type: Option<&str>,
        return_type: Option<&TypeExpr>,
    ) -> Result<(), CompileError> {
        let function_index = self.functions.len();
        let fixed_params = u8::try_from(params.params.len())
            .map_err(|_| CompileError::syntax("Too many parameters", params.span))?;
        let variadic = params.variadic.is_some();
        self.functions.push(CompiledFunction {
            name: name.to_string(),
            method_type: method_type.map(str::to_string),
            fixed_params,
            variadic,
            captures: Vec::new(),
            bindings: Vec::new(),
            assignments: Vec::new(),
            ifs: Vec::new(),
            loops: Vec::new(),
            loop_controls: Vec::new(),
            defers: Vec::new(),
            returns: Vec::new(),
            closes: Vec::new(),
            calls: Vec::new(),
            pcalls: Vec::new(),
            type_checks: Vec::new(),
            register_count: 0,
        });
        let saved_next = self.next_register;
        let saved_high = self.register_high_water;
        let saved_current = self.current_function;
        let saved_function_scope = self.current_function_scope;
        let saved_method = self.current_method.clone();
        let saved_return_annotation = self.current_return_annotation.clone();
        self.current_function = Some(function_index);
        self.current_return_annotation = return_type.cloned();
        self.push_scope();
        self.current_function_scope = Some(self.scopes.len() - 1);
        if let Some(method_type) = method_type {
            self.current_method = Some(method_type.to_string());
            self.insert_symbol_current(
                "self".to_string(),
                Symbol {
                    kind: SymbolKind::Let,
                    register: Some(0),
                    const_value: None,
                    annotation: None,
                },
            );
        }
        self.next_register = u8::from(method_type.is_some());
        self.register_high_water = self.next_register.max(1);

        let mut seen = BTreeSet::new();
        for param in &params.params {
            if !seen.insert(param.name.clone()) {
                return Err(CompileError::syntax(
                    format!("Duplicate parameter '{}'", param.name),
                    param.span,
                ));
            }
            let register = self.allocate_local(param.span)?;
            self.insert_symbol_current(
                param.name.clone(),
                Symbol {
                    kind: SymbolKind::Let,
                    register: Some(register),
                    const_value: None,
                    annotation: param.ty.clone(),
                },
            );
            if let Some(annotation) = &param.ty {
                self.record_type_check(CompiledTypeCheck {
                    boundary: TypeCheckBoundary::FunctionParam,
                    register: Some(register),
                    annotation: annotation.clone(),
                    span: param.span,
                });
            }
        }
        if let Some(variadic) = &params.variadic {
            if !seen.insert(variadic.name.clone()) {
                return Err(CompileError::syntax(
                    format!("Duplicate parameter '{}'", variadic.name),
                    variadic.span,
                ));
            }
            if let Some(annotation) = &variadic.ty {
                let valid = matches!(
                    resolve_annotation(annotation, &self.types),
                    Ok(StaticType::Builtin(TypeTag::Array))
                );
                if !valid {
                    return Err(CompileError::at(
                        ElaraStatus::ErrType,
                        "Variadic parameter must be annotated as array",
                        variadic.span,
                    ));
                }
            }
            let register = self.allocate_local(variadic.span)?;
            self.insert_symbol_current(
                variadic.name.clone(),
                Symbol {
                    kind: SymbolKind::Let,
                    register: Some(register),
                    const_value: None,
                    annotation: variadic.ty.clone(),
                },
            );
            if let Some(annotation) = &variadic.ty {
                self.record_type_check(CompiledTypeCheck {
                    boundary: TypeCheckBoundary::FunctionParam,
                    register: Some(register),
                    annotation: annotation.clone(),
                    span: variadic.span,
                });
            }
        }

        let saved_loops = core::mem::take(&mut self.loop_stack);
        let saved_loop_scopes = core::mem::take(&mut self.loop_scope_stack);
        let result = match body {
            FnBody::Block(block) => self.analyze_block(block),
            FnBody::Expr(expr) => self.analyze_return(expr.span, Some(expr.as_ref())),
        };
        if result.is_ok() {
            let has_defer = self.functions[function_index].has_defer();
            for return_stmt in &mut self.functions[function_index].returns {
                return_stmt.tail_call = return_stmt.direct_call && !has_defer;
            }
        }
        let function_high = self.register_high_water;
        self.loop_stack = saved_loops;
        self.loop_scope_stack = saved_loop_scopes;
        self.pop_scope();
        self.current_function = saved_current;
        self.current_function_scope = saved_function_scope;
        self.current_method = saved_method;
        self.current_return_annotation = saved_return_annotation;
        self.next_register = saved_next;
        self.register_high_water = saved_high;
        self.functions[function_index].register_count = function_high;
        result
    }
}

fn prelude_scope() -> Scope {
    let mut bindings = BTreeMap::new();
    for name in PRELUDE_NAMES {
        bindings.insert(
            (*name).to_string(),
            Symbol {
                kind: SymbolKind::Prelude,
                register: None,
                const_value: None,
                annotation: None,
            },
        );
    }
    Scope {
        bindings,
        saved_register: 0,
        defers: Vec::new(),
        owner: ScopeOwner::Prelude,
    }
}
