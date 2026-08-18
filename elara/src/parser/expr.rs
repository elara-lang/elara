use crate::ast::{AssignOp, Expr, ExprKind, FnLiteral, Literal};
use crate::lexer::{Token, TokenKind, unescape_string};

use super::{ParseError, Parser};

impl<'a> Parser<'a> {
    pub(super) fn parse_expression(&mut self) -> Result<Expr, ParseError> {
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<Expr, ParseError> {
        let start = self.current;
        match start.kind {
            TokenKind::KwNil => {
                self.advance();
                Ok(self.literal_expr(Literal::Nil, &start))
            }
            TokenKind::KwTrue => {
                self.advance();
                Ok(self.literal_expr(Literal::Bool(true), &start))
            }
            TokenKind::KwFalse => {
                self.advance();
                Ok(self.literal_expr(Literal::Bool(false), &start))
            }
            TokenKind::Int => {
                self.advance();
                let value = self.decode_int_literal(&start)?;
                Ok(self.literal_expr(Literal::Int(value), &start))
            }
            TokenKind::Float => {
                self.advance();
                let value = self.decode_float_literal(&start)?;
                Ok(self.literal_expr(Literal::Float(value), &start))
            }
            TokenKind::String => {
                self.advance();
                let value = self.decode_string_literal(&start)?;
                Ok(self.literal_expr(Literal::String(value), &start))
            }
            TokenKind::Ident => {
                self.advance();
                let span = self.span_of(&start);
                Ok(Expr {
                    kind: ExprKind::Ident(start.lexeme.to_string()),
                    span,
                })
            }
            TokenKind::KwSelf => {
                self.advance();
                let span = self.span_of(&start);
                Ok(Expr {
                    kind: ExprKind::SelfExpr,
                    span,
                })
            }
            TokenKind::LParen => self.parse_paren_expr(),
            TokenKind::KwIf => {
                let if_expr = self.parse_if_expr()?;
                let span = if_expr.span;
                Ok(Expr {
                    kind: ExprKind::If(Box::new(if_expr)),
                    span,
                })
            }
            TokenKind::KwMatch => {
                let match_expr = self.parse_match_expr()?;
                let span = match_expr.span;
                Ok(Expr {
                    kind: ExprKind::Match(Box::new(match_expr)),
                    span,
                })
            }
            TokenKind::KwFn => {
                self.advance();
                let params = self.parse_params()?;
                let return_type = if self.eat(TokenKind::Arrow) {
                    Some(self.parse_type_expr()?)
                } else {
                    None
                };
                let body = self.parse_fn_body()?;
                let end = self.previous;
                let span = self.span_from_tokens(&start, &end);
                let literal = FnLiteral {
                    params,
                    return_type,
                    body,
                    span,
                };
                Ok(Expr {
                    kind: ExprKind::Function(Box::new(literal)),
                    span,
                })
            }
            TokenKind::KwYield => {
                self.advance();
                let value = if self.is_yield_end() {
                    None
                } else {
                    Some(Box::new(self.parse_expression()?))
                };
                let end = self.previous;
                Ok(Expr {
                    kind: ExprKind::Yield(value),
                    span: self.span_from_tokens(&start, &end),
                })
            }
            _ => Err(self.syntax_error("expression")),
        }
    }

    fn parse_paren_expr(&mut self) -> Result<Expr, ParseError> {
        let start = self.expect(TokenKind::LParen, "'('")?;
        self.skip_newlines();

        if self.check(TokenKind::RParen) {
            let end = self.advance();
            return Ok(Expr {
                kind: ExprKind::Tuple(Vec::new()),
                span: self.span_from_tokens(&start, &end),
            });
        }

        let first = self.parse_expression()?;
        self.skip_newlines();
        if !self.eat(TokenKind::Comma) {
            let end = self.expect(TokenKind::RParen, "')'")?;
            let span = self.span_from_tokens(&start, &end);
            return Ok(Expr {
                kind: first.kind,
                span,
            });
        }

        self.skip_newlines();
        let mut elements = vec![first];
        while !self.check(TokenKind::RParen) {
            if self.check(TokenKind::Eof) {
                return Err(self.syntax_error("')'"));
            }
            elements.push(self.parse_expression()?);
            self.skip_newlines();
            if !self.eat(TokenKind::Comma) {
                break;
            }
            self.skip_newlines();
        }

        let end = self.expect(TokenKind::RParen, "')'")?;
        Ok(Expr {
            kind: ExprKind::Tuple(elements),
            span: self.span_from_tokens(&start, &end),
        })
    }

    fn literal_expr(&self, literal: Literal, token: &Token<'_>) -> Expr {
        Expr {
            kind: ExprKind::Literal(literal),
            span: self.span_of(token),
        }
    }

    fn is_yield_end(&self) -> bool {
        matches!(
            self.current.kind,
            TokenKind::Newline
                | TokenKind::Semicolon
                | TokenKind::RBrace
                | TokenKind::RParen
                | TokenKind::RBracket
                | TokenKind::Comma
                | TokenKind::Colon
                | TokenKind::Eof
        )
    }

    pub(super) fn decode_int_literal(&self, token: &Token<'_>) -> Result<i64, ParseError> {
        let cleaned: String = token.lexeme.chars().filter(|&ch| ch != '_').collect();
        let parsed = if let Some(hex) = cleaned.strip_prefix("0x").or(cleaned.strip_prefix("0X")) {
            i64::from_str_radix(hex, 16)
        } else if let Some(bin) = cleaned.strip_prefix("0b").or(cleaned.strip_prefix("0B")) {
            i64::from_str_radix(bin, 2)
        } else if let Some(oct) = cleaned.strip_prefix("0o").or(cleaned.strip_prefix("0O")) {
            i64::from_str_radix(oct, 8)
        } else {
            cleaned.parse::<i64>()
        };
        parsed.map_err(|_| self.error_at(token, "valid integer literal"))
    }

    pub(super) fn decode_float_literal(&self, token: &Token<'_>) -> Result<f64, ParseError> {
        let cleaned: String = token.lexeme.chars().filter(|&ch| ch != '_').collect();
        cleaned
            .parse::<f64>()
            .map_err(|_| self.error_at(token, "valid float literal"))
    }

    pub(super) fn decode_string_text(&self, token: &Token<'_>) -> Result<String, ParseError> {
        let bytes = self.decode_string_literal(token)?;
        String::from_utf8(bytes).map_err(|_| self.error_at(token, "UTF-8 string"))
    }

    pub(super) fn decode_string_literal(&self, token: &Token<'_>) -> Result<Vec<u8>, ParseError> {
        let raw = token.lexeme;
        let inner = if raw.starts_with("\"\"\"") && raw.ends_with("\"\"\"") && raw.len() >= 6 {
            &raw[3..raw.len() - 3]
        } else if (raw.starts_with('"') && raw.ends_with('"') && raw.len() >= 2)
            || (raw.starts_with('\'') && raw.ends_with('\'') && raw.len() >= 2)
        {
            &raw[1..raw.len() - 1]
        } else {
            raw
        };

        let mut scratch = Vec::new();
        match unescape_string(inner, &mut scratch) {
            Ok(bytes) => Ok(bytes.to_vec()),
            Err(message) => Err(ParseError {
                status: crate::status::ElaraStatus::ErrSyntax,
                message: message.to_string(),
                line: token.line,
                column: token.column,
            }),
        }
    }
}

pub(super) fn assign_op(kind: TokenKind) -> Option<AssignOp> {
    match kind {
        TokenKind::Assign => Some(AssignOp::Assign),
        TokenKind::PlusAssign => Some(AssignOp::AddAssign),
        TokenKind::MinusAssign => Some(AssignOp::SubAssign),
        TokenKind::StarAssign => Some(AssignOp::MulAssign),
        TokenKind::SlashAssign => Some(AssignOp::DivAssign),
        TokenKind::PercentAssign => Some(AssignOp::ModAssign),
        TokenKind::StarStarAssign => Some(AssignOp::PowAssign),
        TokenKind::AmpAssign => Some(AssignOp::BitAndAssign),
        TokenKind::PipeAssign => Some(AssignOp::BitOrAssign),
        TokenKind::CaretAssign => Some(AssignOp::BitXorAssign),
        TokenKind::ShlAssign => Some(AssignOp::ShlAssign),
        TokenKind::ShrAssign => Some(AssignOp::ShrAssign),
        _ => None,
    }
}
