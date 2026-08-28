use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{ExportItem, FnBody, FnParams, Module, Span, StmtKind};

mod error;
mod expr;
mod folding;
mod ir;
mod stmt;

pub use error::CompileError;
pub use ir::{CompiledBinding, CompiledFunction, CompiledModule, ConstValue};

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
    pub(super) const_value: Option<ConstValue>,
}

#[derive(Debug, Default)]
pub(super) struct Scope {
    pub(super) bindings: BTreeMap<String, Symbol>,
}

pub(super) struct Compiler {
    pub(super) scopes: Vec<Scope>,
    pub(super) pending: Vec<Vec<String>>,
    pub(super) module_bindings: Vec<CompiledBinding>,
    pub(super) functions: Vec<CompiledFunction>,
    pub(super) current_function: Option<usize>,
    pub(super) next_register: u8,
}

pub fn compile_module(module: &Module) -> Result<CompiledModule, CompileError> {
    let mut compiler = Compiler::new();
    compiler.scopes.push(prelude_scope());
    compiler.push_scope();
    compiler.hoist_functions(module)?;
    for statement in &module.statements {
        compiler.analyze_statement(statement)?;
    }
    compiler.pop_scope();
    compiler.scopes.pop();
    Ok(CompiledModule {
        bindings: compiler.module_bindings,
        functions: compiler.functions,
        register_count: compiler.next_register,
    })
}

impl Compiler {
    fn new() -> Self {
        Self {
            scopes: Vec::new(),
            pending: Vec::new(),
            module_bindings: Vec::new(),
            functions: Vec::new(),
            current_function: None,
            next_register: 1,
        }
    }

    fn hoist_functions(&mut self, module: &Module) -> Result<(), CompileError> {
        for statement in &module.statements {
            let declaration = match &statement.kind {
                StmtKind::Fn(decl) => Some(decl.as_ref()),
                StmtKind::Export(export) => match &export.item {
                    ExportItem::Fn(decl) => Some(decl.as_ref()),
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
                        const_value: None,
                    },
                );
            }
        }
        Ok(())
    }

    pub(super) fn push_scope(&mut self) {
        self.scopes.push(Scope::default());
    }

    pub(super) fn pop_scope(&mut self) {
        self.scopes.pop();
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
        for scope in self.scopes.iter().rev() {
            if let Some(symbol) = scope.bindings.get(name) {
                return Some(symbol.clone());
            }
        }
        None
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
        Ok(register)
    }

    pub(super) fn record_binding(&mut self, binding: CompiledBinding) {
        if let Some(index) = self.current_function {
            self.functions[index].bindings.push(binding);
        } else {
            self.module_bindings.push(binding);
        }
    }

    pub(super) fn compile_function(
        &mut self,
        name: &str,
        params: &FnParams,
        body: &FnBody,
        method_type: Option<&str>,
    ) -> Result<(), CompileError> {
        let function_index = self.functions.len();
        self.functions.push(CompiledFunction {
            name: name.to_string(),
            bindings: Vec::new(),
            register_count: 0,
        });
        let saved_next = self.next_register;
        let saved_current = self.current_function;
        self.push_scope();
        self.current_function = Some(function_index);
        self.next_register = u8::from(method_type.is_some());

        let mut seen = BTreeSet::new();
        for param in &params.params {
            if !seen.insert(param.name.clone()) {
                return Err(CompileError::syntax(
                    format!("Duplicate parameter '{}'", param.name),
                    param.span,
                ));
            }
            self.allocate_register(param.span)?;
            self.insert_symbol_current(
                param.name.clone(),
                Symbol {
                    kind: SymbolKind::Let,
                    const_value: None,
                },
            );
        }
        if let Some(variadic) = &params.variadic {
            if !seen.insert(variadic.name.clone()) {
                return Err(CompileError::syntax(
                    format!("Duplicate parameter '{}'", variadic.name),
                    variadic.span,
                ));
            }
            self.allocate_register(variadic.span)?;
            self.insert_symbol_current(
                variadic.name.clone(),
                Symbol {
                    kind: SymbolKind::Let,
                    const_value: None,
                },
            );
        }

        let result = match body {
            FnBody::Block(block) => self.analyze_block(block),
            FnBody::Expr(expr) => self.analyze_expr(expr),
        };
        let register_count = self.next_register;
        self.pop_scope();
        self.current_function = saved_current;
        self.next_register = saved_next;
        self.functions[function_index].register_count = register_count;
        result
    }
}

fn prelude_scope() -> Scope {
    let mut scope = Scope::default();
    for name in PRELUDE_NAMES {
        scope.bindings.insert(
            (*name).to_string(),
            Symbol {
                kind: SymbolKind::Prelude,
                const_value: None,
            },
        );
    }
    scope
}
