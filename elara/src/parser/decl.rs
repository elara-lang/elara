use crate::ast::{
    BindingKind, DeferBody, DeferStmt, ExportItem, ExportStmt, ExportedName, FnBody, FnDecl,
    FnParams, ImportItem, ImportKind, ImportStmt, Param, Pattern, PatternKind, Stmt, StmtKind,
    TypeDecl, VarDecl,
};
use crate::lexer::TokenKind;

use super::{ParseError, Parser};

impl<'a> Parser<'a> {
    pub(super) fn parse_type_decl(&mut self) -> Result<TypeDecl, ParseError> {
        let start = self.expect(TokenKind::KwType, "'type'")?;
        let name = self.expect_type_name()?;
        self.expect(TokenKind::Assign, "'='")?;
        let def = self.parse_type_def()?;
        let end = self.previous;
        Ok(TypeDecl {
            name: name.lexeme.to_string(),
            def,
            span: self.span_from_tokens(&start, &end),
        })
    }

    pub(super) fn parse_fn_decl(&mut self) -> Result<FnDecl, ParseError> {
        let start = self.expect(TokenKind::KwFn, "'fn'")?;
        let first = self.expect_ident("function name")?;

        let (method_type, name) = if self.eat(TokenKind::Colon) {
            let method_name = self.expect_ident("method name")?;
            (
                Some(first.lexeme.to_string()),
                method_name.lexeme.to_string(),
            )
        } else {
            (None, first.lexeme.to_string())
        };

        let params = self.parse_params()?;
        let return_type = if self.eat(TokenKind::Arrow) {
            Some(self.parse_type_expr()?)
        } else {
            None
        };
        let body = self.parse_fn_body()?;
        let end = self.previous;

        Ok(FnDecl {
            name,
            method_type,
            params,
            return_type,
            body,
            span: self.span_from_tokens(&start, &end),
        })
    }

    pub(super) fn parse_params(&mut self) -> Result<FnParams, ParseError> {
        let start = self.expect(TokenKind::LParen, "'('")?;
        let mut params = Vec::new();
        let mut variadic = None;

        self.skip_newlines();
        if !self.check(TokenKind::RParen) {
            loop {
                if self.check(TokenKind::Ellipsis) {
                    let ellipsis = self.advance();
                    if self.current.kind != TokenKind::Ident {
                        return Err(
                            self.exact_error(&self.current, "Variadic parameter requires a name")
                        );
                    }
                    let name = self.expect_ident("variadic parameter name")?;
                    let ty = if self.eat(TokenKind::Colon) {
                        Some(self.parse_type_expr()?)
                    } else {
                        None
                    };
                    let end = self.previous;
                    variadic = Some(Param {
                        name: name.lexeme.to_string(),
                        ty,
                        span: self.span_from_tokens(&ellipsis, &end),
                    });
                    self.skip_newlines();
                    break;
                }

                let name = self.expect_ident("parameter name")?;
                let ty = if self.eat(TokenKind::Colon) {
                    Some(self.parse_type_expr()?)
                } else {
                    None
                };
                let end = self.previous;
                params.push(Param {
                    name: name.lexeme.to_string(),
                    ty,
                    span: self.span_from_tokens(&name, &end),
                });

                self.skip_newlines();
                if !self.eat(TokenKind::Comma) {
                    break;
                }
                self.skip_newlines();
                if self.check(TokenKind::RParen) {
                    break;
                }
            }
        }

        let end = self.expect(TokenKind::RParen, "')'")?;
        Ok(FnParams {
            params,
            variadic,
            span: self.span_from_tokens(&start, &end),
        })
    }

    pub(super) fn parse_fn_body(&mut self) -> Result<FnBody, ParseError> {
        if self.check(TokenKind::LBrace) {
            Ok(FnBody::Block(self.parse_block()?))
        } else if self.eat(TokenKind::Assign) {
            self.skip_newlines();
            Ok(FnBody::Expr(Box::new(self.parse_expression()?)))
        } else {
            Err(self.syntax_error("function body ('{' or '=')"))
        }
    }

    pub(super) fn parse_var_decl(&mut self, kind: BindingKind) -> Result<VarDecl, ParseError> {
        let start = match kind {
            BindingKind::Let => self.expect(TokenKind::KwLet, "'let'")?,
            BindingKind::Var => self.expect(TokenKind::KwVar, "'var'")?,
            BindingKind::Const => self.expect(TokenKind::KwConst, "'const'")?,
        };

        let mut pattern = if kind == BindingKind::Const {
            let token = self.expect_ident("constant name")?;
            let span = self.span_of(&token);
            Pattern {
                kind: PatternKind::Ident {
                    name: token.lexeme.to_string(),
                    ty: None,
                },
                span,
            }
        } else {
            self.parse_pattern()?
        };

        let mut type_ann = if self.eat(TokenKind::Colon) {
            Some(self.parse_type_expr()?)
        } else {
            None
        };

        if type_ann.is_none() {
            if let PatternKind::Ident { ty, .. } = &mut pattern.kind {
                if let Some(inner) = ty.take() {
                    type_ann = Some(inner);
                }
            }
        }

        let init = if self.eat(TokenKind::Assign) {
            self.skip_newlines();
            Some(self.parse_expression()?)
        } else {
            None
        };

        if kind == BindingKind::Const && init.is_none() {
            return Err(self.error_at(&self.current, "initializer for const"));
        }

        let end = self.previous;
        Ok(VarDecl {
            kind,
            pattern,
            type_ann,
            init,
            span: self.span_from_tokens(&start, &end),
        })
    }

    pub(super) fn parse_import_statement(&mut self) -> Result<Stmt, ParseError> {
        let start = self.expect(TokenKind::KwImport, "'import'")?;
        let kind = if self.check(TokenKind::String) {
            let specifier_token = self.advance();
            let specifier = self.decode_string_text(&specifier_token)?;
            let alias = if self.eat(TokenKind::KwAs) {
                Some(self.expect_ident("import alias")?.lexeme.to_string())
            } else {
                None
            };
            ImportKind::Module { specifier, alias }
        } else if self.eat(TokenKind::LBrace) {
            let mut items = Vec::new();
            self.skip_newlines();
            while !self.check(TokenKind::RBrace) {
                let name = self.expect_ident("import name")?;
                let alias = if self.eat(TokenKind::KwAs) {
                    Some(self.expect_ident("import alias")?.lexeme.to_string())
                } else {
                    None
                };
                let end = self.previous;
                items.push(ImportItem {
                    name: name.lexeme.to_string(),
                    alias,
                    span: self.span_from_tokens(&name, &end),
                });
                self.skip_newlines();
                if self.eat(TokenKind::Comma) {
                    self.skip_newlines();
                } else {
                    break;
                }
            }
            self.expect(TokenKind::RBrace, "'}'")?;
            self.skip_newlines();
            self.expect_context_ident("from")?;
            self.skip_newlines();
            let specifier_token = self.expect(TokenKind::String, "module string")?;
            let specifier = self.decode_string_text(&specifier_token)?;
            ImportKind::Named { items, specifier }
        } else {
            return Err(self.syntax_error("module string or '{' after 'import'"));
        };

        let end = self.previous;
        let span = self.span_from_tokens(&start, &end);
        Ok(Stmt {
            kind: StmtKind::Import(Box::new(ImportStmt { kind, span })),
            span,
        })
    }

    pub(super) fn parse_export_statement(&mut self) -> Result<Stmt, ParseError> {
        let start = self.expect(TokenKind::KwExport, "'export'")?;
        let item = match self.current.kind {
            TokenKind::KwType => ExportItem::Type(Box::new(self.parse_type_decl()?)),
            TokenKind::KwFn => ExportItem::Fn(Box::new(self.parse_fn_decl()?)),
            TokenKind::KwLet => ExportItem::Var(Box::new(self.parse_var_decl(BindingKind::Let)?)),
            TokenKind::KwVar => ExportItem::Var(Box::new(self.parse_var_decl(BindingKind::Var)?)),
            TokenKind::KwConst => {
                ExportItem::Var(Box::new(self.parse_var_decl(BindingKind::Const)?))
            }
            TokenKind::LBrace => {
                self.advance();
                let mut names = Vec::new();
                self.skip_newlines();
                while !self.check(TokenKind::RBrace) {
                    let token = self.expect_ident("export name")?;
                    let span = self.span_of(&token);
                    names.push(ExportedName {
                        name: token.lexeme.to_string(),
                        span,
                    });
                    self.skip_newlines();
                    if self.eat(TokenKind::Comma) {
                        self.skip_newlines();
                    } else {
                        break;
                    }
                }
                self.expect(TokenKind::RBrace, "'}'")?;
                ExportItem::Names(names)
            }
            _ => {
                return Err(self.syntax_error("exportable declaration or '{'"));
            }
        };

        let end = self.previous;
        let span = self.span_from_tokens(&start, &end);
        Ok(Stmt {
            kind: StmtKind::Export(Box::new(ExportStmt { item, span })),
            span,
        })
    }

    pub(super) fn parse_defer_statement(&mut self) -> Result<Stmt, ParseError> {
        let start = self.expect(TokenKind::KwDefer, "'defer'")?;
        let body = match self.current.kind {
            TokenKind::LBrace => DeferBody::Block(self.parse_block()?),
            TokenKind::KwLet => DeferBody::Var(Box::new(self.parse_var_decl(BindingKind::Let)?)),
            TokenKind::KwVar => DeferBody::Var(Box::new(self.parse_var_decl(BindingKind::Var)?)),
            TokenKind::KwConst => {
                DeferBody::Var(Box::new(self.parse_var_decl(BindingKind::Const)?))
            }
            _ => {
                return Err(self.syntax_error("block or let/var declaration after 'defer'"));
            }
        };
        let end = self.previous;
        let span = self.span_from_tokens(&start, &end);
        Ok(Stmt {
            kind: StmtKind::Defer(Box::new(DeferStmt { body, span })),
            span,
        })
    }

    pub(super) fn parse_return_statement(&mut self) -> Result<Stmt, ParseError> {
        let start = self.expect(TokenKind::KwReturn, "'return'")?;
        let value = if self.is_statement_end() {
            None
        } else {
            Some(Box::new(self.parse_expression()?))
        };
        let end = self.previous;
        Ok(Stmt {
            kind: StmtKind::Return(value),
            span: self.span_from_tokens(&start, &end),
        })
    }
}
