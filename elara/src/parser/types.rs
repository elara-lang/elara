use crate::ast::{FieldDecl, TypeDef, TypeExpr, TypeExprKind, VariantDecl};
use crate::lexer::TokenKind;

use super::{ParseError, Parser};

impl<'a> Parser<'a> {
    pub(super) fn parse_type_expr(&mut self) -> Result<TypeExpr, ParseError> {
        let mut ty = self.parse_type_atom()?;
        while self.eat(TokenKind::Question) {
            let end = self.previous;
            let span = ty.span.merge(self.span_of(&end));
            ty = TypeExpr {
                kind: TypeExprKind::Optional(Box::new(ty)),
                span,
            };
        }
        Ok(ty)
    }

    pub(super) fn expect_type_name(&mut self) -> Result<crate::lexer::Token<'a>, ParseError> {
        if self.check(TokenKind::Ident) || self.check(TokenKind::KwNil) {
            Ok(self.advance())
        } else {
            Err(self.syntax_error("type name"))
        }
    }

    fn parse_type_atom(&mut self) -> Result<TypeExpr, ParseError> {
        if self.check(TokenKind::LParen) {
            self.parse_tuple_type()
        } else {
            let token = self.expect_type_name()?;
            let span = self.span_of(&token);
            Ok(TypeExpr {
                kind: TypeExprKind::Named(token.lexeme.to_string()),
                span,
            })
        }
    }

    fn parse_tuple_type(&mut self) -> Result<TypeExpr, ParseError> {
        let start = self.expect(TokenKind::LParen, "'('")?;
        self.skip_newlines();

        if self.check(TokenKind::RParen) {
            let end = self.advance();
            return Ok(TypeExpr {
                kind: TypeExprKind::Tuple(Vec::new()),
                span: self.span_from_tokens(&start, &end),
            });
        }

        let first = self.parse_type_expr()?;
        self.skip_newlines();
        if !self.eat(TokenKind::Comma) {
            let end = self.expect(TokenKind::RParen, "')'")?;
            return Ok(TypeExpr {
                kind: first.kind,
                span: self.span_from_tokens(&start, &end),
            });
        }

        self.skip_newlines();
        let mut elements = vec![first];
        while !self.check(TokenKind::RParen) {
            if self.check(TokenKind::Eof) {
                return Err(self.syntax_error("')'"));
            }
            elements.push(self.parse_type_expr()?);
            self.skip_newlines();
            if !self.eat(TokenKind::Comma) {
                break;
            }
            self.skip_newlines();
        }

        let end = self.expect(TokenKind::RParen, "')'")?;
        Ok(TypeExpr {
            kind: TypeExprKind::Tuple(elements),
            span: self.span_from_tokens(&start, &end),
        })
    }

    pub(super) fn parse_type_def(&mut self) -> Result<TypeDef, ParseError> {
        if self.eat(TokenKind::KwStruct) {
            Ok(TypeDef::Struct(self.parse_struct_body()?))
        } else if self.eat(TokenKind::KwEnum) {
            Ok(TypeDef::Enum(self.parse_enum_body()?))
        } else {
            Ok(TypeDef::Alias(self.parse_type_expr()?))
        }
    }

    fn parse_struct_body(&mut self) -> Result<Vec<FieldDecl>, ParseError> {
        self.expect(TokenKind::LBrace, "'{'")?;
        let fields = self.parse_field_list(TokenKind::RBrace)?;
        self.expect(TokenKind::RBrace, "'}'")?;
        Ok(fields)
    }

    fn parse_enum_body(&mut self) -> Result<Vec<VariantDecl>, ParseError> {
        self.expect(TokenKind::LBrace, "'{'")?;
        self.skip_newlines();
        let mut variants = Vec::new();

        while !self.check(TokenKind::RBrace) {
            let name = self.expect_ident("variant name")?;
            let fields = if self.eat(TokenKind::LParen) {
                let fields = self.parse_field_list(TokenKind::RParen)?;
                self.expect(TokenKind::RParen, "')'")?;
                fields
            } else {
                Vec::new()
            };
            let end = self.previous;
            variants.push(VariantDecl {
                name: name.lexeme.to_string(),
                fields,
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
        Ok(variants)
    }

    fn parse_field_list(&mut self, end: TokenKind) -> Result<Vec<FieldDecl>, ParseError> {
        let mut fields = Vec::new();
        self.skip_newlines();
        while !self.check(end) {
            let field = self.parse_field_decl()?;
            fields.push(field);
            self.skip_newlines();
            if self.eat(TokenKind::Comma) {
                self.skip_newlines();
            } else {
                break;
            }
        }
        Ok(fields)
    }

    fn parse_field_decl(&mut self) -> Result<FieldDecl, ParseError> {
        let name = self.expect_ident("field name")?;
        self.expect(TokenKind::Colon, "':'")?;
        let ty = self.parse_type_expr()?;
        let end = self.previous;
        Ok(FieldDecl {
            name: name.lexeme.to_string(),
            ty,
            span: self.span_from_tokens(&name, &end),
        })
    }
}
