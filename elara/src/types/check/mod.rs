use std::collections::BTreeMap;

use crate::ast::{
    BindingKind, Block, ElseBranch, ExportItem, FnBody, FnDecl, FnLiteral, IfExpr, MatchArmBody,
    MatchExpr, Module, Pattern, PatternKind, Span, Stmt, StmtKind, VarDecl,
};
use crate::types::decl::{ModuleTypes, TypeDeclKind, TypeError};
use crate::types::info::TypeTag;
use crate::types::static_type::{StaticType, assignable, resolve_annotation};

mod expr;

#[derive(Debug, Clone)]
pub(super) struct FunctionSig {
    pub(super) params: Vec<StaticType>,
    pub(super) return_type: StaticType,
    pub(super) return_annotation: Option<StaticType>,
}

pub(super) struct TypeChecker<'a> {
    pub(super) types: &'a ModuleTypes,
    pub(super) functions: BTreeMap<String, FunctionSig>,
    pub(super) scopes: Vec<BTreeMap<String, StaticType>>,
    pub(super) current_return: Option<StaticType>,
    pub(super) current_fn_name: Option<String>,
}

pub fn check_module(module: &Module, types: &ModuleTypes) -> Result<(), TypeError> {
    let mut checker = TypeChecker::new(types);
    checker.collect_functions(module)?;
    checker.scopes.push(BTreeMap::new());
    for statement in &module.statements {
        checker.check_statement(statement)?;
    }
    Ok(())
}

impl<'a> TypeChecker<'a> {
    fn new(types: &'a ModuleTypes) -> Self {
        Self {
            types,
            functions: BTreeMap::new(),
            scopes: Vec::new(),
            current_return: None,
            current_fn_name: None,
        }
    }

    fn collect_functions(&mut self, module: &Module) -> Result<(), TypeError> {
        for statement in &module.statements {
            match &statement.kind {
                StmtKind::Fn(decl) => self.register_function(decl)?,
                StmtKind::Export(export) => {
                    if let ExportItem::Fn(decl) = &export.item {
                        self.register_function(decl)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn register_function(&mut self, decl: &FnDecl) -> Result<(), TypeError> {
        let signature = self.resolve_signature(decl)?;
        self.functions.insert(decl.name.clone(), signature);
        Ok(())
    }

    fn resolve_signature(&self, decl: &FnDecl) -> Result<FunctionSig, TypeError> {
        let mut params = Vec::new();
        for param in &decl.params.params {
            params.push(self.resolve_param_type(param.ty.as_ref())?);
        }
        let return_annotation = match &decl.return_type {
            Some(ty) => Some(resolve_annotation(ty, self.types)?),
            None => None,
        };
        Ok(FunctionSig {
            params,
            return_type: return_annotation.clone().unwrap_or(StaticType::Any),
            return_annotation,
        })
    }

    fn resolve_param_type(
        &self,
        annotation: Option<&crate::ast::TypeExpr>,
    ) -> Result<StaticType, TypeError> {
        match annotation {
            Some(ty) => resolve_annotation(ty, self.types),
            None => Ok(StaticType::Any),
        }
    }

    pub(super) fn lookup_variable(&self, name: &str) -> StaticType {
        for scope in self.scopes.iter().rev() {
            if let Some(ty) = scope.get(name) {
                return ty.clone();
            }
        }
        StaticType::Any
    }

    fn declare(&mut self, name: String, ty: StaticType) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name, ty);
        }
    }

    pub(super) fn check_assignable(
        &self,
        expected: &StaticType,
        actual: &StaticType,
        span: Span,
    ) -> Result<(), TypeError> {
        if assignable(expected, actual) {
            return Ok(());
        }
        Err(TypeError::new(
            format!(
                "Type mismatch: expected {}, got {}",
                expected.render(),
                actual.render()
            ),
            span,
        ))
    }

    fn check_statement(&mut self, statement: &Stmt) -> Result<(), TypeError> {
        match &statement.kind {
            StmtKind::Type(_) | StmtKind::Import(_) => Ok(()),
            StmtKind::Fn(decl) => self.check_function(decl),
            StmtKind::Var(var) => self.check_var_decl(var),
            StmtKind::Export(export) => match &export.item {
                ExportItem::Type(_) | ExportItem::Names(_) => Ok(()),
                ExportItem::Fn(decl) => self.check_function(decl),
                ExportItem::Var(var) => self.check_var_decl(var),
            },
            StmtKind::Defer(defer) => match &defer.body {
                crate::ast::DeferBody::Block(block) => {
                    let _ = self.check_block_type(block)?;
                    Ok(())
                }
                crate::ast::DeferBody::Var(var) => self.check_var_decl(var),
            },
            StmtKind::Return(value) => self.check_return(statement.span, value.as_deref()),
            StmtKind::Break | StmtKind::Continue => Ok(()),
            StmtKind::If(if_expr) => {
                let _ = self.check_if_type(if_expr)?;
                Ok(())
            }
            StmtKind::While(while_stmt) => {
                let _ = self.expr_type(&while_stmt.condition)?;
                let _ = self.check_block_type(&while_stmt.body)?;
                Ok(())
            }
            StmtKind::Loop(loop_stmt) => {
                let _ = self.check_block_type(&loop_stmt.body)?;
                Ok(())
            }
            StmtKind::For(for_stmt) => {
                let _ = self.expr_type(&for_stmt.iterable)?;
                self.scopes.push(BTreeMap::new());
                let mut result = Ok(());
                for pattern in &for_stmt.bindings.patterns {
                    if let Err(error) = self.bind_pattern(pattern, None) {
                        result = Err(error);
                        break;
                    }
                }
                if result.is_ok() {
                    result = self.check_block_type(&for_stmt.body).map(|_| ());
                }
                self.scopes.pop();
                result
            }
            StmtKind::Match(match_expr) => {
                let _ = self.check_match_type(match_expr)?;
                Ok(())
            }
            StmtKind::Block(block) => {
                let _ = self.check_block_type(block)?;
                Ok(())
            }
            StmtKind::Assign { target, value, .. } => self.check_assignment(target, value),
            StmtKind::Expr(expr_stmt) => {
                let _ = self.expr_type(&expr_stmt.expr)?;
                Ok(())
            }
        }
    }

    fn check_var_decl(&mut self, var: &VarDecl) -> Result<(), TypeError> {
        let annotation = match &var.type_ann {
            Some(ty) => Some(resolve_annotation(ty, self.types)?),
            None => None,
        };
        let init_type = match &var.init {
            Some(expr) => Some(self.expr_type(expr)?),
            None => None,
        };
        if let (Some(expected), Some(actual)) = (&annotation, &init_type) {
            let span = var.init.as_ref().map_or(var.span, |expr| expr.span);
            self.check_assignable(expected, actual, span)?;
        }
        let binding_type = if var.kind == BindingKind::Const {
            init_type.unwrap_or(StaticType::Any)
        } else {
            annotation.unwrap_or(StaticType::Any)
        };
        self.bind_pattern(&var.pattern, Some(&binding_type))
    }

    fn check_assignment(
        &mut self,
        target: &crate::ast::Expr,
        value: &crate::ast::Expr,
    ) -> Result<(), TypeError> {
        use crate::ast::ExprKind;

        let target_type = match &target.kind {
            ExprKind::Ident(name) => Some(self.lookup_variable(name)),
            ExprKind::Field { object, name } => {
                let object_type = self.expr_type(object)?;
                if let StaticType::Struct(struct_name) = object_type {
                    self.struct_field_type(&struct_name, name)?
                } else {
                    None
                }
            }
            _ => {
                let _ = self.expr_type(target)?;
                None
            }
        };
        let actual = self.expr_type(value)?;
        if let Some(expected) = target_type {
            self.check_assignable(&expected, &actual, value.span)?;
        }
        Ok(())
    }

    fn check_return(
        &mut self,
        span: Span,
        value: Option<&crate::ast::Expr>,
    ) -> Result<(), TypeError> {
        let actual = match value {
            Some(expr) => self.expr_type(expr)?,
            None => StaticType::Builtin(TypeTag::Nil),
        };
        if let Some(expected) = self.current_return.clone() {
            let report_span = value.map_or(span, |expr| expr.span);
            self.check_assignable(&expected, &actual, report_span)?;
        }
        Ok(())
    }

    fn check_function(&mut self, decl: &FnDecl) -> Result<(), TypeError> {
        let signature = match self.functions.get(&decl.name).cloned() {
            Some(signature) => signature,
            None => self.resolve_signature(decl)?,
        };
        self.scopes.push(BTreeMap::new());
        for (index, param) in decl.params.params.iter().enumerate() {
            let ty = signature
                .params
                .get(index)
                .cloned()
                .unwrap_or(StaticType::Any);
            self.declare(param.name.clone(), ty);
        }
        if let Some(variadic) = &decl.params.variadic {
            let ty = self.resolve_param_type(variadic.ty.as_ref())?;
            self.declare(variadic.name.clone(), ty);
        }

        let saved_return = self.current_return.take();
        let saved_name = self.current_fn_name.take();
        self.current_return = signature.return_annotation.clone();
        self.current_fn_name = Some(decl.name.clone());

        let result = self.check_function_body(&decl.name, &decl.body, decl.span);

        self.current_return = saved_return;
        self.current_fn_name = saved_name;
        self.scopes.pop();
        result
    }

    pub(super) fn check_function_literal(&mut self, literal: &FnLiteral) -> Result<(), TypeError> {
        let return_annotation = match &literal.return_type {
            Some(ty) => Some(resolve_annotation(ty, self.types)?),
            None => None,
        };
        self.scopes.push(BTreeMap::new());
        for param in &literal.params.params {
            let ty = self.resolve_param_type(param.ty.as_ref())?;
            self.declare(param.name.clone(), ty);
        }
        if let Some(variadic) = &literal.params.variadic {
            let ty = self.resolve_param_type(variadic.ty.as_ref())?;
            self.declare(variadic.name.clone(), ty);
        }

        let saved_return = self.current_return.take();
        let saved_name = self.current_fn_name.take();
        self.current_return = return_annotation;
        self.current_fn_name = Some("<anonymous>".to_string());

        let result = self.check_function_body("<anonymous>", &literal.body, literal.span);

        self.current_return = saved_return;
        self.current_fn_name = saved_name;
        self.scopes.pop();
        result
    }

    fn check_function_body(
        &mut self,
        name: &str,
        body: &FnBody,
        span: Span,
    ) -> Result<(), TypeError> {
        match body {
            FnBody::Block(block) => {
                let _ = self.check_block_type(block)?;
                if let Some(expected) = self.current_return.clone()
                    && requires_value_return(&expected)
                    && !block_always_returns(block)
                {
                    return Err(TypeError::new(
                        format!("Function '{name}' must return '{}'", expected.render()),
                        span,
                    ));
                }
                Ok(())
            }
            FnBody::Expr(expr) => {
                let actual = self.expr_type(expr)?;
                if let Some(expected) = self.current_return.clone() {
                    self.check_assignable(&expected, &actual, expr.span)?;
                }
                Ok(())
            }
        }
    }

    pub(super) fn check_block_type(&mut self, block: &Block) -> Result<StaticType, TypeError> {
        self.scopes.push(BTreeMap::new());
        let mut result = Ok(StaticType::Any);
        let count = block.statements.len();
        for (index, statement) in block.statements.iter().enumerate() {
            let is_last = index + 1 == count;
            if is_last {
                if let StmtKind::Expr(expr_stmt) = &statement.kind {
                    match self.expr_type(&expr_stmt.expr) {
                        Ok(ty) => {
                            result = Ok(if expr_stmt.has_semicolon {
                                StaticType::Any
                            } else {
                                ty
                            });
                        }
                        Err(error) => {
                            result = Err(error);
                            break;
                        }
                    }
                } else if let Err(error) = self.check_statement(statement) {
                    result = Err(error);
                    break;
                }
            } else if let Err(error) = self.check_statement(statement) {
                result = Err(error);
                break;
            }
        }
        self.scopes.pop();
        result
    }

    pub(super) fn check_if_type(&mut self, if_expr: &IfExpr) -> Result<StaticType, TypeError> {
        let _ = self.expr_type(&if_expr.condition)?;
        let then_type = self.check_block_type(&if_expr.then_block)?;
        let else_type = match &if_expr.else_branch {
            Some(branch) => match branch.as_ref() {
                ElseBranch::If(nested) => self.check_if_type(nested)?,
                ElseBranch::Block(block) => self.check_block_type(block)?,
            },
            None => StaticType::Any,
        };
        if then_type == else_type {
            Ok(then_type)
        } else {
            Ok(StaticType::Any)
        }
    }

    pub(super) fn check_match_type(
        &mut self,
        match_expr: &MatchExpr,
    ) -> Result<StaticType, TypeError> {
        let _ = self.expr_type(&match_expr.subject)?;
        let mut result_type: Option<StaticType> = None;
        for arm in &match_expr.arms {
            self.scopes.push(BTreeMap::new());
            let mut arm_result = self.bind_pattern(&arm.pattern, None);
            if arm_result.is_ok()
                && let Some(guard) = &arm.guard
            {
                arm_result = self.expr_type(guard).map(|_| ());
            }
            let body_type = match arm_result {
                Ok(()) => match &arm.body {
                    MatchArmBody::Block(block) => self.check_block_type(block),
                    MatchArmBody::Expr(expr) => self.expr_type(expr),
                },
                Err(error) => Err(error),
            };
            self.scopes.pop();
            let body_type = body_type?;
            result_type = match result_type {
                None => Some(body_type),
                Some(existing) if existing == body_type => Some(existing),
                Some(_) => Some(StaticType::Any),
            };
        }
        Ok(result_type.unwrap_or(StaticType::Any))
    }

    pub(super) fn bind_pattern(
        &mut self,
        pattern: &Pattern,
        whole: Option<&StaticType>,
    ) -> Result<(), TypeError> {
        match &pattern.kind {
            PatternKind::Wildcard | PatternKind::Literal(_) => Ok(()),
            PatternKind::Ident { name, ty } => {
                let resolved = match ty {
                    Some(annotation) => Some(resolve_annotation(annotation, self.types)?),
                    None => whole.cloned(),
                };
                self.declare(name.clone(), resolved.unwrap_or(StaticType::Any));
                Ok(())
            }
            PatternKind::Tuple(elements) => {
                let tuple_types = match whole {
                    Some(StaticType::Tuple(types)) => Some(types),
                    _ => None,
                };
                for (index, element) in elements.iter().enumerate() {
                    let sub = tuple_types.and_then(|types| types.get(index));
                    self.bind_pattern(element, sub)?;
                }
                Ok(())
            }
            PatternKind::Array { elements, rest } => {
                for element in elements {
                    self.bind_pattern(element, None)?;
                }
                if let Some(Some(name)) = rest {
                    self.declare(name.clone(), StaticType::Any);
                }
                Ok(())
            }
            PatternKind::Struct { name, fields, .. } => {
                let struct_whole = match whole {
                    Some(StaticType::Struct(whole_name)) if whole_name == name => whole,
                    _ => None,
                };
                for field in fields {
                    let field_type = if let Some(StaticType::Struct(_)) = struct_whole {
                        self.struct_field_type(name, &field.name)?
                    } else {
                        None
                    };
                    self.bind_pattern(&field.pattern, field_type.as_ref())?;
                }
                Ok(())
            }
            PatternKind::Enum { payload, .. } => {
                match payload {
                    crate::ast::EnumPatternPayload::Unit => {}
                    crate::ast::EnumPatternPayload::Tuple(elements) => {
                        for element in elements {
                            self.bind_pattern(element, None)?;
                        }
                    }
                    crate::ast::EnumPatternPayload::Struct { fields, .. } => {
                        for field in fields {
                            self.bind_pattern(&field.pattern, None)?;
                        }
                    }
                }
                Ok(())
            }
            PatternKind::Or(alternatives) => {
                if let Some(first) = alternatives.first() {
                    self.bind_pattern(first, whole)?;
                }
                Ok(())
            }
        }
    }

    pub(super) fn struct_field_type(
        &self,
        struct_name: &str,
        field_name: &str,
    ) -> Result<Option<StaticType>, TypeError> {
        let Some(declaration) = self.types.get(struct_name) else {
            return Ok(None);
        };
        let TypeDeclKind::Struct(struct_decl) = &declaration.kind else {
            return Ok(None);
        };
        let Some(field) = struct_decl
            .fields
            .iter()
            .find(|field| field.name == field_name)
        else {
            return Ok(None);
        };
        Ok(Some(resolve_annotation(&field.ty, self.types)?))
    }

    pub(super) fn enum_variant_fields(
        &self,
        enum_name: &str,
        variant_name: &str,
    ) -> Result<Option<Vec<StaticType>>, TypeError> {
        let Some(declaration) = self.types.get(enum_name) else {
            return Ok(None);
        };
        let TypeDeclKind::Enum(enum_decl) = &declaration.kind else {
            return Ok(None);
        };
        let Some(variant) = enum_decl
            .variants
            .iter()
            .find(|variant| variant.name == variant_name)
        else {
            return Ok(None);
        };
        let mut fields = Vec::with_capacity(variant.fields.len());
        for field in &variant.fields {
            fields.push(resolve_annotation(&field.ty, self.types)?);
        }
        Ok(Some(fields))
    }
}

fn requires_value_return(expected: &StaticType) -> bool {
    !matches!(
        expected,
        StaticType::Any | StaticType::Optional(_) | StaticType::Builtin(TypeTag::Nil)
    )
}

fn block_always_returns(block: &Block) -> bool {
    for statement in &block.statements {
        if statement_always_returns(statement) {
            return true;
        }
    }
    false
}

fn statement_always_returns(statement: &Stmt) -> bool {
    match &statement.kind {
        StmtKind::Return(_) => true,
        StmtKind::Block(block) => block_always_returns(block),
        StmtKind::If(if_expr) => if_always_returns(if_expr),
        StmtKind::Match(match_expr) => {
            !match_expr.arms.is_empty()
                && match_expr.arms.iter().all(|arm| match &arm.body {
                    MatchArmBody::Block(block) => block_always_returns(block),
                    MatchArmBody::Expr(_) => false,
                })
        }
        _ => false,
    }
}

fn if_always_returns(if_expr: &IfExpr) -> bool {
    if !block_always_returns(&if_expr.then_block) {
        return false;
    }
    match &if_expr.else_branch {
        Some(branch) => match branch.as_ref() {
            ElseBranch::If(nested) => if_always_returns(nested),
            ElseBranch::Block(block) => block_always_returns(block),
        },
        None => false,
    }
}
