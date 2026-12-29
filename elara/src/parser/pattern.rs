use std::collections::BTreeSet;

use crate::ast::{EnumPatternPayload, FieldPattern, Literal, Pattern, PatternKind};
use crate::lexer::TokenKind;
use crate::status::ElaraStatus;

use super::{ParseError, Parser};

impl<'a> Parser<'a> {
    pub(super) fn parse_pattern(&mut self) -> Result<Pattern, ParseError> {
        let first = self.parse_pattern_alternative()?;
        if !self.check(TokenKind::Pipe) {
            return Ok(first);
        }

        let first_names = bound_names(&first);
        let mut span = first.span;
        let mut alternatives = vec![first];

        while self.check(TokenKind::Pipe) {
            let pipe = self.advance();
            self.skip_newlines();
            let alternative = self.parse_pattern_alternative()?;
            let alternative_names = bound_names(&alternative);
            if alternative_names != first_names {
                return Err(ParseError {
                    status: ElaraStatus::ErrSyntax,
                    message: "Alternative patterns must bind the same names".to_string(),
                    line: pipe.line,
                    column: pipe.column,
                });
            }
            span = span.merge(alternative.span);
            alternatives.push(alternative);
        }

        Ok(Pattern {
            kind: PatternKind::Or(alternatives),
            span,
        })
    }

    fn parse_pattern_alternative(&mut self) -> Result<Pattern, ParseError> {
        let token = self.current;
        match token.kind {
            TokenKind::Ident if token.lexeme == "_" => {
                self.advance();
                Ok(Pattern {
                    kind: PatternKind::Wildcard,
                    span: self.span_of(&token),
                })
            }
            TokenKind::Ident | TokenKind::KwType => self.parse_ident_pattern(),
            TokenKind::Minus => self.parse_negative_literal(),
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
            TokenKind::LParen => self.parse_tuple_pattern(),
            TokenKind::LBracket => self.parse_array_pattern(),
            TokenKind::Ellipsis => {
                Err(self.exact_error(&token, "Spread is only valid in calls and array literals"))
            }
            _ => Err(self.syntax_error("pattern")),
        }
    }

    fn parse_ident_pattern(&mut self) -> Result<Pattern, ParseError> {
        let name = if self.check(TokenKind::KwType) {
            self.advance()
        } else {
            self.expect_ident("pattern")?
        };

        if self.eat(TokenKind::Dot) {
            let variant = self.expect_ident("enum variant")?;
            let payload = if self.eat(TokenKind::LParen) {
                let patterns = self.parse_pattern_list(TokenKind::RParen)?;
                self.expect(TokenKind::RParen, "')'")?;
                EnumPatternPayload::Tuple(patterns)
            } else if self.eat(TokenKind::LBrace) {
                let (fields, has_rest) = self.parse_struct_pattern_body()?;
                EnumPatternPayload::Struct { fields, has_rest }
            } else {
                EnumPatternPayload::Unit
            };
            let end = self.previous;
            return Ok(Pattern {
                kind: PatternKind::Enum {
                    type_name: name.lexeme.to_string(),
                    variant: variant.lexeme.to_string(),
                    payload,
                },
                span: self.span_from_tokens(&name, &end),
            });
        }

        if self.eat(TokenKind::LBrace) {
            let (fields, has_rest) = self.parse_struct_pattern_body()?;
            let end = self.previous;
            return Ok(Pattern {
                kind: PatternKind::Struct {
                    name: name.lexeme.to_string(),
                    fields,
                    has_rest,
                },
                span: self.span_from_tokens(&name, &end),
            });
        }

        let ty = if self.eat(TokenKind::Colon) {
            Some(self.parse_type_expr()?)
        } else {
            None
        };
        let end = self.previous;
        Ok(Pattern {
            kind: PatternKind::Ident {
                name: name.lexeme.to_string(),
                ty,
            },
            span: self.span_from_tokens(&name, &end),
        })
    }

    fn parse_tuple_pattern(&mut self) -> Result<Pattern, ParseError> {
        let start = self.expect(TokenKind::LParen, "'('")?;
        self.skip_newlines();

        if self.check(TokenKind::RParen) {
            let end = self.advance();
            return Ok(Pattern {
                kind: PatternKind::Tuple(Vec::new()),
                span: self.span_from_tokens(&start, &end),
            });
        }

        let first = self.parse_pattern()?;
        self.skip_newlines();
        if !self.eat(TokenKind::Comma) {
            let end = self.expect(TokenKind::RParen, "')'")?;
            return Ok(Pattern {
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
            elements.push(self.parse_pattern()?);
            self.skip_newlines();
            if !self.eat(TokenKind::Comma) {
                break;
            }
            self.skip_newlines();
        }

        let end = self.expect(TokenKind::RParen, "')'")?;
        Ok(Pattern {
            kind: PatternKind::Tuple(elements),
            span: self.span_from_tokens(&start, &end),
        })
    }

    fn parse_array_pattern(&mut self) -> Result<Pattern, ParseError> {
        let start = self.expect(TokenKind::LBracket, "'['")?;
        self.skip_newlines();
        let mut elements = Vec::new();
        let mut rest = None;

        while !self.check(TokenKind::RBracket) {
            if self.check(TokenKind::Eof) {
                return Err(self.syntax_error("']'"));
            }

            if self.eat(TokenKind::DotDot) {
                self.skip_newlines();
                let name = if self.current.kind == TokenKind::Ident {
                    Some(self.advance().lexeme.to_string())
                } else {
                    None
                };
                rest = Some(name);
                self.skip_newlines();
                break;
            }

            elements.push(self.parse_pattern()?);
            self.skip_newlines();
            if self.eat(TokenKind::Comma) {
                self.skip_newlines();
            } else if self.check(TokenKind::DotDot) {
                // The rest pattern may follow without another comma.
            } else {
                break;
            }
        }

        let end = self.expect(TokenKind::RBracket, "']'")?;
        Ok(Pattern {
            kind: PatternKind::Array { elements, rest },
            span: self.span_from_tokens(&start, &end),
        })
    }

    fn parse_pattern_list(&mut self, end: TokenKind) -> Result<Vec<Pattern>, ParseError> {
        let mut patterns = Vec::new();
        self.skip_newlines();
        while !self.check(end) {
            patterns.push(self.parse_pattern()?);
            self.skip_newlines();
            if self.eat(TokenKind::Comma) {
                self.skip_newlines();
            } else {
                break;
            }
        }
        Ok(patterns)
    }

    fn parse_struct_pattern_body(&mut self) -> Result<(Vec<FieldPattern>, bool), ParseError> {
        self.skip_newlines();
        let mut fields = Vec::new();
        let mut has_rest = false;

        while !self.check(TokenKind::RBrace) {
            if self.check(TokenKind::Eof) {
                return Err(self.syntax_error("'}'"));
            }
            if self.eat(TokenKind::DotDot) {
                has_rest = true;
                self.skip_newlines();
                break;
            }

            let name = self.expect_ident("field pattern name")?;
            let pattern = if self.eat(TokenKind::Colon) {
                self.skip_newlines();
                self.parse_pattern()?
            } else {
                let span = self.span_of(&name);
                Pattern {
                    kind: PatternKind::Ident {
                        name: name.lexeme.to_string(),
                        ty: None,
                    },
                    span,
                }
            };
            let end = self.previous;
            fields.push(FieldPattern {
                name: name.lexeme.to_string(),
                pattern,
                span: self.span_from_tokens(&name, &end),
            });

            self.skip_newlines();
            if self.eat(TokenKind::Comma) {
                self.skip_newlines();
            } else if self.check(TokenKind::DotDot) {
                // A rest pattern may follow without another comma.
            } else {
                break;
            }
        }

        self.expect(TokenKind::RBrace, "'}'")?;
        Ok((fields, has_rest))
    }

    fn parse_negative_literal(&mut self) -> Result<Pattern, ParseError> {
        let minus = self.expect(TokenKind::Minus, "'-'")?;
        let token = self.current;
        match token.kind {
            TokenKind::Int => {
                self.advance();
                let value = self.decode_int_literal(&token)?;
                let span = self.span_from_tokens(&minus, &token);
                Ok(Pattern {
                    kind: PatternKind::Literal(Literal::Int(-value)),
                    span,
                })
            }
            TokenKind::Float => {
                self.advance();
                let value = self.decode_float_literal(&token)?;
                let span = self.span_from_tokens(&minus, &token);
                Ok(Pattern {
                    kind: PatternKind::Literal(Literal::Float(-value)),
                    span,
                })
            }
            _ => Err(self.syntax_error("integer or float literal after '-'")),
        }
    }

    fn literal_pattern(&self, literal: Literal, token: &crate::lexer::Token<'_>) -> Pattern {
        Pattern {
            kind: PatternKind::Literal(literal),
            span: self.span_of(token),
        }
    }
}

fn bound_names(pattern: &Pattern) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    collect_bound_names(pattern, &mut names);
    names
}

fn collect_bound_names(pattern: &Pattern, names: &mut BTreeSet<String>) {
    match &pattern.kind {
        PatternKind::Wildcard | PatternKind::Literal(_) => {}
        PatternKind::Ident { name, .. } => {
            names.insert(name.clone());
        }
        PatternKind::Tuple(elements) => {
            for element in elements {
                collect_bound_names(element, names);
            }
        }
        PatternKind::Array { elements, rest } => {
            for element in elements {
                collect_bound_names(element, names);
            }
            if let Some(Some(name)) = rest {
                names.insert(name.clone());
            }
        }
        PatternKind::Struct { fields, .. } => {
            for field in fields {
                collect_bound_names(&field.pattern, names);
            }
        }
        PatternKind::Enum { payload, .. } => match payload {
            EnumPatternPayload::Unit => {}
            EnumPatternPayload::Tuple(elements) => {
                for element in elements {
                    collect_bound_names(element, names);
                }
            }
            EnumPatternPayload::Struct { fields, .. } => {
                for field in fields {
                    collect_bound_names(&field.pattern, names);
                }
            }
        },
        PatternKind::Or(alternatives) => {
            for alternative in alternatives {
                collect_bound_names(alternative, names);
            }
        }
    }
}
