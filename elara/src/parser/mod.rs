use std::collections::HashSet;

use crate::ast::{Block, ExprStmt, Module, Span, Stmt, StmtKind};
use crate::lexer::{Lexer, Token, TokenKind};
use crate::status::ElaraStatus;

mod control;
mod decl;
mod expr;
mod pattern;
mod types;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub status: ElaraStatus,
    pub message: String,
    pub line: u32,
    pub column: u32,
}

#[derive(Debug, Clone, Default)]
pub struct KnownTypeNames {
    pub structs: HashSet<String>,
    pub enums: HashSet<String>,
    pub aliases: HashSet<String>,
}

#[derive(Clone)]
pub struct Parser<'a> {
    pub(super) source: &'a str,
    pub(super) lexer: Lexer<'a>,
    pub(super) current: Token<'a>,
    pub(super) previous: Token<'a>,
    pub(super) struct_types: HashSet<String>,
    pub(super) enum_types: HashSet<String>,
    pub(super) alias_types: HashSet<String>,
}

impl<'a> Parser<'a> {
    pub fn new(source: &'a str) -> Self {
        let mut lexer = Lexer::new(source);
        let current = lexer.next_token();
        let (struct_types, enum_types, alias_types) = collect_type_decls(source);
        Self {
            source,
            lexer,
            current,
            previous: Token {
                kind: TokenKind::Eof,
                lexeme: "",
                line: 1,
                column: 1,
            },
            struct_types,
            enum_types,
            alias_types,
        }
    }

    pub fn new_with_types(source: &'a str, known: &KnownTypeNames) -> Self {
        let mut parser = Self::new(source);
        parser.struct_types.extend(known.structs.iter().cloned());
        parser.enum_types.extend(known.enums.iter().cloned());
        parser.alias_types.extend(known.aliases.iter().cloned());
        parser
    }

    pub fn parse_module(&mut self) -> Result<Module, ParseError> {
        self.skip_newlines();
        let start = self.current;
        let mut statements = Vec::new();

        while !self.check(TokenKind::Eof) {
            let statement = self.parse_statement()?;
            let statement = self.finish_statement(statement)?;
            statements.push(statement);
            self.skip_newlines();
        }

        let end = self.current;
        let span = self.span_from_tokens(&start, &end);
        Ok(Module { statements, span })
    }

    pub(super) fn parse_statement(&mut self) -> Result<Stmt, ParseError> {
        let start = self.current;
        match start.kind {
            TokenKind::KwType
                if matches!(
                    self.peek_next_kind(),
                    Some(TokenKind::Ident | TokenKind::KwNil)
                ) =>
            {
                let decl = self.parse_type_decl()?;
                let span = decl.span;
                Ok(Stmt {
                    kind: StmtKind::Type(Box::new(decl)),
                    span,
                })
            }
            TokenKind::KwFn => {
                let decl = self.parse_fn_decl()?;
                let span = decl.span;
                Ok(Stmt {
                    kind: StmtKind::Fn(Box::new(decl)),
                    span,
                })
            }
            TokenKind::KwLet => {
                let decl = self.parse_var_decl(crate::ast::BindingKind::Let)?;
                let span = decl.span;
                Ok(Stmt {
                    kind: StmtKind::Var(Box::new(decl)),
                    span,
                })
            }
            TokenKind::KwVar => {
                let decl = self.parse_var_decl(crate::ast::BindingKind::Var)?;
                let span = decl.span;
                Ok(Stmt {
                    kind: StmtKind::Var(Box::new(decl)),
                    span,
                })
            }
            TokenKind::KwConst => {
                let decl = self.parse_var_decl(crate::ast::BindingKind::Const)?;
                let span = decl.span;
                Ok(Stmt {
                    kind: StmtKind::Var(Box::new(decl)),
                    span,
                })
            }
            TokenKind::KwDefer => self.parse_defer_statement(),
            TokenKind::KwReturn => self.parse_return_statement(),
            TokenKind::KwBreak => {
                let token = self.advance();
                Ok(Stmt {
                    kind: StmtKind::Break,
                    span: self.span_of(&token),
                })
            }
            TokenKind::KwContinue => {
                let token = self.advance();
                Ok(Stmt {
                    kind: StmtKind::Continue,
                    span: self.span_of(&token),
                })
            }
            TokenKind::KwIf => {
                let if_expr = self.parse_if_expr()?;
                let span = if_expr.span;
                Ok(Stmt {
                    kind: StmtKind::If(Box::new(if_expr)),
                    span,
                })
            }
            TokenKind::KwWhile => self.parse_while_statement(),
            TokenKind::KwLoop => self.parse_loop_statement(),
            TokenKind::KwFor => self.parse_for_statement(),
            TokenKind::KwMatch => {
                let match_expr = self.parse_match_expr()?;
                let span = match_expr.span;
                Ok(Stmt {
                    kind: StmtKind::Match(Box::new(match_expr)),
                    span,
                })
            }
            TokenKind::KwImport => self.parse_import_statement(),
            TokenKind::KwExport => self.parse_export_statement(),
            TokenKind::LBrace => {
                let block = self.parse_block()?;
                let span = block.span;
                Ok(Stmt {
                    kind: StmtKind::Block(block),
                    span,
                })
            }
            _ => {
                let target = self.parse_expression()?;
                if let Some(op) = expr::assign_op(self.current.kind) {
                    self.advance();
                    self.skip_newlines();
                    let value = self.parse_expression()?;
                    let span = target.span.merge(value.span);
                    return Ok(Stmt {
                        kind: StmtKind::Assign {
                            op,
                            target: Box::new(target),
                            value: Box::new(value),
                        },
                        span,
                    });
                }
                let span = target.span;
                Ok(Stmt {
                    kind: StmtKind::Expr(ExprStmt {
                        expr: target,
                        has_semicolon: false,
                    }),
                    span,
                })
            }
        }
    }

    pub(super) fn parse_block(&mut self) -> Result<Block, ParseError> {
        let start = self.expect(TokenKind::LBrace, "'{'")?;
        self.skip_newlines();
        let mut statements = Vec::new();

        while !self.check(TokenKind::RBrace) {
            if self.check(TokenKind::Eof) {
                return Err(self.syntax_error("'}'"));
            }
            let statement = self.parse_statement()?;
            let statement = self.finish_statement(statement)?;
            statements.push(statement);
            self.skip_newlines();
        }

        let end = self.expect(TokenKind::RBrace, "'}'")?;
        Ok(Block {
            statements,
            span: self.span_from_tokens(&start, &end),
        })
    }

    fn finish_statement(&mut self, mut statement: Stmt) -> Result<Stmt, ParseError> {
        if self.check(TokenKind::Semicolon) {
            self.advance();
            if let StmtKind::Expr(expr_stmt) = &mut statement.kind {
                expr_stmt.has_semicolon = true;
            }
            while self.check(TokenKind::Semicolon) {
                self.advance();
            }
            self.skip_newlines();
        } else if self.check(TokenKind::Newline) {
            self.skip_newlines();
        } else if self.check(TokenKind::RBrace) || self.check(TokenKind::Eof) {
            // No terminator is required before the end of a block or module.
        } else {
            return Err(self.syntax_error("statement terminator (';' or newline)"));
        }
        Ok(statement)
    }

    pub(super) fn check(&self, kind: TokenKind) -> bool {
        self.current.kind == kind
    }

    pub(super) fn is_struct_type(&self, name: &str) -> bool {
        self.struct_types.contains(name)
    }

    pub(super) fn is_enum_type(&self, name: &str) -> bool {
        self.enum_types.contains(name)
    }

    pub(super) fn is_alias_type(&self, name: &str) -> bool {
        self.alias_types.contains(name)
    }

    pub(super) fn peek_next_kind(&self) -> Option<TokenKind> {
        let mut lexer = self.lexer.clone();
        Some(lexer.next_token().kind)
    }

    pub(super) fn is_method_call_start(&self) -> bool {
        if !self.check(TokenKind::Colon) {
            return false;
        }
        let mut lexer = self.lexer.clone();
        let name = lexer.next_token();
        if name.kind != TokenKind::Ident {
            return false;
        }
        lexer.next_token().kind == TokenKind::LParen
    }

    pub(super) fn exact_error(&self, token: &Token<'_>, message: &str) -> ParseError {
        ParseError {
            status: ElaraStatus::ErrSyntax,
            message: message.to_string(),
            line: token.line,
            column: token.column,
        }
    }

    pub(super) fn eat(&mut self, kind: TokenKind) -> bool {
        if self.check(kind) {
            self.advance();
            true
        } else {
            false
        }
    }

    pub(super) fn advance(&mut self) -> Token<'a> {
        let token = self.current;
        self.previous = token;
        self.current = self.lexer.next_token();
        token
    }

    pub(super) fn expect(
        &mut self,
        kind: TokenKind,
        expected: &str,
    ) -> Result<Token<'a>, ParseError> {
        if self.check(kind) {
            Ok(self.advance())
        } else {
            Err(self.syntax_error(expected))
        }
    }

    pub(super) fn expect_ident(&mut self, expected: &str) -> Result<Token<'a>, ParseError> {
        if self.current.kind == TokenKind::Ident {
            Ok(self.advance())
        } else {
            Err(self.syntax_error(expected))
        }
    }

    pub(super) fn expect_context_ident(&mut self, name: &str) -> Result<Token<'a>, ParseError> {
        if self.current.kind == TokenKind::Ident && self.current.lexeme == name {
            Ok(self.advance())
        } else {
            Err(self.syntax_error(&format!("'{name}'")))
        }
    }

    pub(super) fn skip_newlines(&mut self) {
        while self.check(TokenKind::Newline) {
            self.advance();
        }
    }

    pub(super) fn is_statement_end(&self) -> bool {
        matches!(
            self.current.kind,
            TokenKind::Newline | TokenKind::Semicolon | TokenKind::RBrace | TokenKind::Eof
        )
    }

    pub(super) fn syntax_error(&self, expected: &str) -> ParseError {
        self.error_at(&self.current, expected)
    }

    pub(super) fn error_at(&self, token: &Token<'_>, expected: &str) -> ParseError {
        if token.kind == TokenKind::Error {
            return ParseError {
                status: ElaraStatus::ErrSyntax,
                message: token.lexeme.to_string(),
                line: token.line,
                column: token.column,
            };
        }

        let found = match token.kind {
            TokenKind::Eof => "end of file".to_string(),
            TokenKind::Newline => "newline".to_string(),
            _ => format!("'{}'", token.lexeme),
        };

        ParseError {
            status: ElaraStatus::ErrSyntax,
            message: format!("expected {expected}, found {found}"),
            line: token.line,
            column: token.column,
        }
    }

    pub(super) fn span_of(&self, token: &Token<'_>) -> Span {
        let start = (token.lexeme.as_ptr() as usize).saturating_sub(self.source.as_ptr() as usize);
        Span {
            start,
            end: start + token.lexeme.len(),
            line: token.line,
            column: token.column,
        }
    }

    pub(super) fn span_from_tokens(&self, start: &Token<'_>, end: &Token<'_>) -> Span {
        let start_span = self.span_of(start);
        let end_span = self.span_of(end);
        Span {
            start: start_span.start.min(end_span.start),
            end: end_span.end.max(start_span.end),
            line: start_span.line,
            column: start_span.column,
        }
    }
}

pub fn parse_module(source: &str) -> Result<Module, ParseError> {
    let mut parser = Parser::new(source);
    parser.parse_module()
}

pub fn parse_module_with_types(source: &str, known: &KnownTypeNames) -> Result<Module, ParseError> {
    let mut parser = Parser::new_with_types(source, known);
    parser.parse_module()
}

fn collect_type_decls(source: &str) -> (HashSet<String>, HashSet<String>, HashSet<String>) {
    let mut struct_types = HashSet::new();
    let mut enum_types = HashSet::new();
    let mut alias_types = HashSet::new();
    let mut lexer = Lexer::new(source);
    let mut recent: Vec<Token<'_>> = Vec::new();

    loop {
        let token = lexer.next_token();
        match token.kind {
            TokenKind::Newline => continue,
            TokenKind::Eof | TokenKind::Error => break,
            _ => {}
        }

        if recent.len() == 3
            && recent[0].kind == TokenKind::KwType
            && recent[1].kind == TokenKind::Ident
            && recent[2].kind == TokenKind::Assign
        {
            let name = recent[1].lexeme.to_string();
            match token.kind {
                TokenKind::KwStruct => {
                    struct_types.insert(name);
                }
                TokenKind::KwEnum => {
                    enum_types.insert(name);
                }
                _ => {
                    alias_types.insert(name);
                }
            }
        }

        recent.push(token);
        if recent.len() > 3 {
            recent.remove(0);
        }
    }

    (struct_types, enum_types, alias_types)
}
