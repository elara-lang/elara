use super::expr::{AssignOp, Expr};
use super::patterns::Pattern;
use super::span::Span;
use super::types::{TypeDecl, TypeExpr};

#[derive(Debug, Clone, PartialEq)]
pub struct Module {
    pub statements: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StmtKind {
    Type(Box<TypeDecl>),
    Fn(Box<FnDecl>),
    Var(Box<VarDecl>),
    Import(Box<ImportStmt>),
    Export(Box<ExportStmt>),
    Defer(Box<DeferStmt>),
    Return(Option<Box<Expr>>),
    Break,
    Continue,
    If(Box<IfExpr>),
    While(Box<WhileStmt>),
    Loop(Box<LoopStmt>),
    For(Box<ForStmt>),
    Match(Box<MatchExpr>),
    Block(Block),
    Assign {
        op: AssignOp,
        target: Box<Expr>,
        value: Box<Expr>,
    },
    Expr(ExprStmt),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExprStmt {
    pub expr: Expr,
    pub has_semicolon: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub statements: Vec<Stmt>,
    pub span: Span,
}

impl Block {
    pub fn value_expression(&self) -> Option<&Expr> {
        match self.statements.last()? {
            Stmt {
                kind: StmtKind::Expr(expr_stmt),
                ..
            } if !expr_stmt.has_semicolon => Some(&expr_stmt.expr),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingKind {
    Let,
    Var,
    Const,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VarDecl {
    pub kind: BindingKind,
    pub pattern: Pattern,
    pub type_ann: Option<TypeExpr>,
    pub init: Option<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub name: String,
    pub ty: Option<TypeExpr>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FnParams {
    pub params: Vec<Param>,
    pub variadic: Option<Param>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FnBody {
    Block(Block),
    Expr(Box<Expr>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct FnDecl {
    pub name: String,
    pub method_type: Option<String>,
    pub params: FnParams,
    pub return_type: Option<TypeExpr>,
    pub body: FnBody,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FnLiteral {
    pub params: FnParams,
    pub return_type: Option<TypeExpr>,
    pub body: FnBody,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportStmt {
    pub kind: ImportKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ImportKind {
    Module {
        specifier: String,
        alias: Option<String>,
    },
    Named {
        items: Vec<ImportItem>,
        specifier: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportItem {
    pub name: String,
    pub alias: Option<String>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExportStmt {
    pub item: ExportItem,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExportItem {
    Type(Box<TypeDecl>),
    Fn(Box<FnDecl>),
    Var(Box<VarDecl>),
    Names(Vec<ExportedName>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExportedName {
    pub name: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeferStmt {
    pub body: DeferBody,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DeferBody {
    Block(Block),
    Var(Box<VarDecl>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct IfExpr {
    pub condition: Box<Expr>,
    pub then_block: Block,
    pub else_branch: Option<Box<ElseBranch>>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ElseBranch {
    If(Box<IfExpr>),
    Block(Block),
}

#[derive(Debug, Clone, PartialEq)]
pub struct WhileStmt {
    pub condition: Box<Expr>,
    pub body: Block,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoopStmt {
    pub body: Block,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ForBindings {
    pub patterns: Vec<Pattern>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ForStmt {
    pub bindings: ForBindings,
    pub iterable: Box<Expr>,
    pub body: Block,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MatchExpr {
    pub subject: Box<Expr>,
    pub arms: Vec<MatchArm>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MatchArm {
    pub pattern: Pattern,
    pub guard: Option<Box<Expr>>,
    pub body: MatchArmBody,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MatchArmBody {
    Block(Block),
    Expr(Box<Expr>),
}
