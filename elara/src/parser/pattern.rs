use crate::ast::{Literal, Pattern, PatternKind};
use crate::lexer::TokenKind;

use super::{ParseError, Parser};

impl<'a> Parser<'a> {
    pub(super) fn parse_pattern(&mut self) -> Result<Pattern, ParseError> {
        let token = self.current;
        match token.kind {
            TokenKind::Ident if token.lexeme == "_" => {
                self.advance();
                Ok(Pattern {
                    kind: PatternKind::Wildcard,
                    span: self.span_of(&token),
                })
            }
            TokenKind::Ident => {
                self.advance();
                Ok(Pattern {
                    kind: PatternKind::Ident {
                        name: token.lexeme.to_string(),
                        ty: None,
                    },
                    span: self.span_of(&token),
                })
            }
            TokenKind::KwNil => {
                self.advance();
                Ok(self.literal_pattern(Literal::Nil, &token))
            }
            TokenKind::KwTrue => {
                self.advance();
                Ok(self.literal_pattern(Literal::Bool(true), &token))
            }
            TokenKind::KwFalse => {
                self.advance();
                Ok(self.literal_pattern(Literal::Bool(false), &token))
            }
            TokenKind::Int => {
                self.advance();
                let value = self.decode_int_literal(&token)?;
                Ok(self.literal_pattern(Literal::Int(value), &token))
            }
            TokenKind::Float => {
                self.advance();
                let value = self.decode_float_literal(&token)?;
                Ok(self.literal_pattern(Literal::Float(value), &token))
            }
            TokenKind::String => {
                self.advance();
                let value = self.decode_string_literal(&token)?;
                Ok(self.literal_pattern(Literal::String(value), &token))
            }
            _ => Err(self.syntax_error("pattern")),
        }
    }

    fn literal_pattern(&self, literal: Literal, token: &crate::lexer::Token<'_>) -> Pattern {
        Pattern {
            kind: PatternKind::Literal(literal),
            span: self.span_of(token),
        }
    }
}
