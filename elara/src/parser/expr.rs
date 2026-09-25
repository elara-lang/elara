use crate::ast::{
    Arg, AssignOp, BinaryOp, Expr, ExprKind, FnLiteral, InterpPart, Literal, MapEntry, MapKey,
    StructFieldInit, UnaryOp,
};
use crate::lexer::{Token, TokenKind, unescape_string};

use super::{ParseError, Parser};

const EXPR_MIN_BP: u8 = 10;
const PREFIX_BP: u8 = 160;
const RANGE_BP: u8 = 120;

impl<'a> Parser<'a> {
    pub(super) fn parse_expression(&mut self) -> Result<Expr, ParseError> {
        self.parse_bp(EXPR_MIN_BP, false, true)
    }

    pub(super) fn parse_for_iterable(&mut self) -> Result<Expr, ParseError> {
        self.parse_bp(EXPR_MIN_BP, true, true)
    }

    fn parse_bp(
        &mut self,
        min_bp: u8,
        allow_range: bool,
        allow_method_colon: bool,
    ) -> Result<Expr, ParseError> {
        let mut lhs = self.parse_prefix()?;
        let mut range_built = false;

        loop {
            let kind = self.current.kind;

            if assign_op(kind).is_some() {
                break;
            }

            if range_built && allow_range && self.operator_continues_range(kind, allow_method_colon)
            {
                return Err(self.exact_error(
                    &self.current,
                    "Range expression is only valid in a for loop",
                ));
            }

            let postfix = matches!(
                kind,
                TokenKind::LParen | TokenKind::LBracket | TokenKind::Dot
            ) || (kind == TokenKind::Colon
                && allow_method_colon
                && self.is_method_call_start());
            if postfix {
                let (lbp, _) = kind.binding_power();
                if lbp <= min_bp {
                    break;
                }
                lhs = self.parse_postfix(lhs)?;
                continue;
            }

            if kind == TokenKind::Question {
                let (lbp, rbp) = kind.binding_power();
                if lbp <= min_bp {
                    break;
                }
                self.advance();
                self.skip_newlines();
                let checkpoint = self.clone();
                let then_expr = match self.parse_bp(EXPR_MIN_BP, false, true) {
                    Ok(expr) if self.check(TokenKind::Colon) => expr,
                    _ => {
                        *self = checkpoint;
                        self.parse_bp(EXPR_MIN_BP, false, false)?
                    }
                };
                self.skip_newlines();
                self.expect(TokenKind::Colon, "':'")?;
                self.skip_newlines();
                let else_expr = self.parse_bp(rbp, false, true)?;
                let span = lhs.span.merge(else_expr.span);
                lhs = Expr {
                    kind: ExprKind::Ternary {
                        condition: Box::new(lhs),
                        then_expr: Box::new(then_expr),
                        else_expr: Box::new(else_expr),
                    },
                    span,
                };
                continue;
            }

            if matches!(kind, TokenKind::DotDot | TokenKind::DotDotEq) {
                let (lbp, rbp) = kind.binding_power();
                if lbp <= min_bp {
                    break;
                }
                let op_token = self.advance();
                if !allow_range {
                    return Err(
                        self.exact_error(&op_token, "Range expression is only valid in a for loop")
                    );
                }
                let inclusive = op_token.kind == TokenKind::DotDotEq;
                self.skip_newlines();
                let end = self.parse_bp(rbp, false, true)?;
                let mut end_span = end.span;
                let step = if self.check(TokenKind::Colon) {
                    self.advance();
                    self.skip_newlines();
                    let step = self.parse_bp(RANGE_BP, false, true)?;
                    end_span = step.span;
                    Some(Box::new(step))
                } else {
                    None
                };
                if matches!(self.current.kind, TokenKind::DotDot | TokenKind::DotDotEq) {
                    return Err(self.syntax_error("non-associative range operator"));
                }
                let span = lhs.span.merge(end_span);
                lhs = Expr {
                    kind: ExprKind::Range {
                        start: Box::new(lhs),
                        end: Box::new(end),
                        inclusive,
                        step,
                    },
                    span,
                };
                range_built = true;
                continue;
            }

            let Some(op) = binary_op(kind) else {
                break;
            };
            let (lbp, rbp) = kind.binding_power();
            if lbp <= min_bp {
                break;
            }
            self.advance();
            self.skip_newlines();
            let rhs = self.parse_bp(rbp, false, true)?;
            let span = lhs.span.merge(rhs.span);
            lhs = Expr {
                kind: ExprKind::Binary {
                    op,
                    left: Box::new(lhs),
                    right: Box::new(rhs),
                },
                span,
            };
        }

        Ok(lhs)
    }

    fn operator_continues_range(&self, kind: TokenKind, allow_method_colon: bool) -> bool {
        matches!(
            kind,
            TokenKind::LParen
                | TokenKind::LBracket
                | TokenKind::Dot
                | TokenKind::Question
                | TokenKind::DotDot
                | TokenKind::DotDotEq
        ) || binary_op(kind).is_some()
            || (kind == TokenKind::Colon && allow_method_colon && self.is_method_call_start())
    }

    fn parse_prefix(&mut self) -> Result<Expr, ParseError> {
        let start = self.current;
        if start.kind == TokenKind::Ellipsis {
            return Err(
                self.exact_error(&start, "Spread is only valid in calls and array literals")
            );
        }
        if let Some(op) = prefix_op(start.kind) {
            self.advance();
            let operand = self.parse_bp(PREFIX_BP, false, true)?;
            let span = self.span_of(&start).merge(operand.span);
            return Ok(Expr {
                kind: ExprKind::Unary {
                    op,
                    expr: Box::new(operand),
                },
                span,
            });
        }

        if start.kind == TokenKind::KwYield {
            self.advance();
            let value = if self.is_yield_end() {
                None
            } else {
                Some(Box::new(self.parse_bp(EXPR_MIN_BP, false, true)?))
            };
            let end = self.previous;
            return Ok(Expr {
                kind: ExprKind::Yield(value),
                span: self.span_from_tokens(&start, &end),
            });
        }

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
            TokenKind::KwType => {
                let token = self.advance();
                let span = self.span_of(&token);
                Ok(Expr {
                    kind: ExprKind::Ident("type".to_string()),
                    span,
                })
            }
            TokenKind::Ident => {
                let name = start.lexeme.to_string();
                if self.is_enum_type(&name) {
                    if self.peek_next_kind() == Some(TokenKind::Dot) {
                        self.advance();
                        return self.parse_enum_constructor(&start, name);
                    }
                    return Err(self
                        .exact_error(&start, &format!("Type '{name}' cannot be used as a value")));
                }
                if self.is_struct_type(&name) {
                    if self.peek_next_kind() == Some(TokenKind::LBrace) {
                        self.advance();
                        return self.parse_struct_literal_body(&start, name);
                    }
                    return Err(self
                        .exact_error(&start, &format!("Type '{name}' cannot be used as a value")));
                }
                if self.is_alias_type(&name) {
                    return Err(self
                        .exact_error(&start, &format!("Type '{name}' cannot be used as a value")));
                }
                self.advance();
                let span = self.span_of(&start);
                Ok(Expr {
                    kind: ExprKind::Ident(name),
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
            TokenKind::InterpStart => self.parse_interpolation(),
            TokenKind::LParen => self.parse_paren_expr(),
            TokenKind::LBracket => self.parse_array_literal(),
            TokenKind::LBrace => self.parse_map_literal(),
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
            _ => Err(self.syntax_error("expression")),
        }
    }

    fn parse_enum_constructor(
        &mut self,
        start: &Token<'a>,
        type_name: String,
    ) -> Result<Expr, ParseError> {
        self.expect(TokenKind::Dot, "'.'")?;
        let variant = self.expect_ident("enum variant")?;
        let args = if self.eat(TokenKind::LParen) {
            self.parse_argument_list(TokenKind::RParen, false)?
        } else {
            Vec::new()
        };
        let end = self.previous;
        Ok(Expr {
            kind: ExprKind::EnumConstructor {
                type_name,
                variant: variant.lexeme.to_string(),
                args,
            },
            span: self.span_from_tokens(start, &end),
        })
    }

    fn parse_postfix(&mut self, object: Expr) -> Result<Expr, ParseError> {
        match self.current.kind {
            TokenKind::LParen => {
                self.advance();
                let args = self.parse_argument_list(TokenKind::RParen, true)?;
                let end = self.previous;
                let span = object.span.merge(self.span_of(&end));
                Ok(Expr {
                    kind: ExprKind::Call {
                        callee: Box::new(object),
                        args,
                    },
                    span,
                })
            }
            TokenKind::Colon => {
                self.advance();
                let name = self.expect_ident("method name")?;
                self.expect(TokenKind::LParen, "'('")?;
                let args = self.parse_argument_list(TokenKind::RParen, true)?;
                let end = self.previous;
                let span = object.span.merge(self.span_of(&end));
                Ok(Expr {
                    kind: ExprKind::MethodCall {
                        object: Box::new(object),
                        name: name.lexeme.to_string(),
                        args,
                    },
                    span,
                })
            }
            TokenKind::LBracket => {
                self.advance();
                self.skip_newlines();
                let index = self.parse_expression()?;
                self.skip_newlines();
                let end = self.expect(TokenKind::RBracket, "']'")?;
                let span = object.span.merge(self.span_of(&end));
                Ok(Expr {
                    kind: ExprKind::Index {
                        object: Box::new(object),
                        index: Box::new(index),
                    },
                    span,
                })
            }
            TokenKind::Dot => {
                self.advance();
                let name = self.expect_ident("field name")?;
                let span = object.span.merge(self.span_of(&name));
                Ok(Expr {
                    kind: ExprKind::Field {
                        object: Box::new(object),
                        name: name.lexeme.to_string(),
                    },
                    span,
                })
            }
            _ => Err(self.syntax_error("postfix operator")),
        }
    }

    fn parse_argument_list(
        &mut self,
        end: TokenKind,
        allow_spread: bool,
    ) -> Result<Vec<Arg>, ParseError> {
        let expected = if end == TokenKind::RParen {
            "')'"
        } else {
            "']'"
        };
        let mut args = Vec::new();
        self.skip_newlines();

        while !self.check(end) {
            if self.check(TokenKind::Eof) {
                return Err(self.syntax_error(expected));
            }
            let arg_start = self.current;
            let spread = if self.check(TokenKind::Ellipsis) {
                if !allow_spread {
                    return Err(self.exact_error(
                        &self.current,
                        "Spread is only valid in calls and array literals",
                    ));
                }
                self.advance();
                true
            } else {
                false
            };
            let expr = self.parse_expression()?;
            let end_token = self.previous;
            args.push(Arg {
                expr,
                spread,
                span: self.span_from_tokens(&arg_start, &end_token),
            });
            self.skip_newlines();
            if self.eat(TokenKind::Comma) {
                self.skip_newlines();
            } else {
                break;
            }
        }

        self.expect(end, expected)?;
        Ok(args)
    }

    fn parse_array_literal(&mut self) -> Result<Expr, ParseError> {
        let start = self.expect(TokenKind::LBracket, "'['")?;
        let args = self.parse_argument_list(TokenKind::RBracket, true)?;
        let end = self.previous;
        Ok(Expr {
            kind: ExprKind::Array(args),
            span: self.span_from_tokens(&start, &end),
        })
    }

    fn parse_struct_literal_body(
        &mut self,
        start: &Token<'a>,
        type_name: String,
    ) -> Result<Expr, ParseError> {
        self.expect(TokenKind::LBrace, "'{'")?;
        self.skip_newlines();
        let mut fields = Vec::new();

        while !self.check(TokenKind::RBrace) {
            if self.check(TokenKind::Eof) {
                return Err(self.syntax_error("'}'"));
            }
            if self.check(TokenKind::Ellipsis) {
                return Err(self.exact_error(
                    &self.current,
                    "Spread is only valid in calls and array literals",
                ));
            }
            let field = self.expect_ident("field name")?;
            let value = if self.eat(TokenKind::Colon) {
                self.skip_newlines();
                self.parse_expression()?
            } else {
                Expr {
                    kind: ExprKind::Ident(field.lexeme.to_string()),
                    span: self.span_of(&field),
                }
            };
            let end = self.previous;
            fields.push(StructFieldInit {
                name: field.lexeme.to_string(),
                value,
                span: self.span_from_tokens(&field, &end),
            });
            self.skip_newlines();
            if self.eat(TokenKind::Comma) {
                self.skip_newlines();
            } else {
                break;
            }
        }

        let end = self.expect(TokenKind::RBrace, "'}'")?;
        Ok(Expr {
            kind: ExprKind::StructLiteral { type_name, fields },
            span: self.span_from_tokens(start, &end),
        })
    }

    fn parse_map_literal(&mut self) -> Result<Expr, ParseError> {
        let start = self.expect(TokenKind::LBrace, "'{'")?;
        let mut entries = Vec::new();
        self.skip_newlines();

        while !self.check(TokenKind::RBrace) {
            if self.check(TokenKind::Eof) {
                return Err(self.syntax_error("'}'"));
            }
            if self.check(TokenKind::Ellipsis) {
                return Err(self.exact_error(
                    &self.current,
                    "Spread is only valid in calls and array literals",
                ));
            }
            let entry_start = self.current;
            let (key, shorthand) = if self.eat(TokenKind::LBracket) {
                self.skip_newlines();
                let key = self.parse_expression()?;
                self.skip_newlines();
                self.expect(TokenKind::RBracket, "']'")?;
                (MapKey::Computed(key), None)
            } else if self.check(TokenKind::String) {
                let token = self.advance();
                let value = self.decode_string_literal(&token)?;
                let expr = self.literal_expr(Literal::String(value), &token);
                (MapKey::Computed(expr), None)
            } else {
                let name = self.expect_ident("map key")?;
                (MapKey::Ident(name.lexeme.to_string()), Some(name))
            };

            let value = if self.eat(TokenKind::Colon) {
                self.skip_newlines();
                self.parse_expression()?
            } else if let Some(name) = shorthand {
                Expr {
                    kind: ExprKind::Ident(name.lexeme.to_string()),
                    span: self.span_of(&name),
                }
            } else {
                return Err(self.syntax_error("':' after computed map key"));
            };

            let end = self.previous;
            entries.push(MapEntry {
                key,
                value,
                span: self.span_from_tokens(&entry_start, &end),
            });
            self.skip_newlines();
            if self.eat(TokenKind::Comma) {
                self.skip_newlines();
            } else {
                break;
            }
        }

        let end = self.expect(TokenKind::RBrace, "'}'")?;
        Ok(Expr {
            kind: ExprKind::Map(entries),
            span: self.span_from_tokens(&start, &end),
        })
    }

    fn parse_interpolation(&mut self) -> Result<Expr, ParseError> {
        let start = self.expect(TokenKind::InterpStart, "string interpolation start")?;
        let is_triple = start.lexeme.starts_with("\"\"\"");
        let opening_len = if is_triple { 3 } else { 1 };
        let inner = if start.lexeme.ends_with('{') && start.lexeme.len() > opening_len {
            &start.lexeme[opening_len..start.lexeme.len() - 1]
        } else {
            ""
        };
        let mut parts = vec![InterpPart::Literal(
            self.decode_string_segment(inner, &start)?,
        )];

        loop {
            let expr = self.parse_expression()?;
            parts.push(InterpPart::Expr(expr));
            match self.current.kind {
                TokenKind::InterpMid => {
                    let mid = self.advance();
                    let without_prefix = mid.lexeme.strip_prefix('}').unwrap_or(mid.lexeme);
                    let inner = without_prefix.strip_suffix('{').unwrap_or(without_prefix);
                    parts.push(InterpPart::Literal(
                        self.decode_string_segment(inner, &mid)?,
                    ));
                }
                TokenKind::InterpEnd => {
                    let end = self.advance();
                    let raw = end.lexeme.strip_prefix('}').unwrap_or(end.lexeme);
                    let close_len = if is_triple { 3 } else { 1 };
                    let inner = if raw.len() >= close_len {
                        &raw[..raw.len() - close_len]
                    } else {
                        raw
                    };
                    parts.push(InterpPart::Literal(
                        self.decode_string_segment(inner, &end)?,
                    ));
                    return Ok(Expr {
                        kind: ExprKind::InterpString(parts),
                        span: self.span_from_tokens(&start, &end),
                    });
                }
                _ => {
                    return Err(self.syntax_error("string interpolation terminator"));
                }
            }
        }
    }

    fn decode_string_segment(
        &self,
        segment: &str,
        token: &Token<'_>,
    ) -> Result<Vec<u8>, ParseError> {
        let mut scratch = Vec::new();
        match unescape_string(segment, &mut scratch) {
            Ok(bytes) => Ok(bytes.to_vec()),
            Err(message) => Err(self.exact_error(token, message)),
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

fn binary_op(kind: TokenKind) -> Option<BinaryOp> {
    match kind {
        TokenKind::Plus => Some(BinaryOp::Add),
        TokenKind::Minus => Some(BinaryOp::Sub),
        TokenKind::Star => Some(BinaryOp::Mul),
        TokenKind::Slash => Some(BinaryOp::Div),
        TokenKind::Percent => Some(BinaryOp::Mod),
        TokenKind::StarStar => Some(BinaryOp::Pow),
        TokenKind::Eq => Some(BinaryOp::Eq),
        TokenKind::Ne => Some(BinaryOp::Ne),
        TokenKind::Lt => Some(BinaryOp::Lt),
        TokenKind::Le => Some(BinaryOp::Le),
        TokenKind::Gt => Some(BinaryOp::Gt),
        TokenKind::Ge => Some(BinaryOp::Ge),
        TokenKind::KwIn => Some(BinaryOp::In),
        TokenKind::Amp => Some(BinaryOp::BitAnd),
        TokenKind::Pipe => Some(BinaryOp::BitOr),
        TokenKind::Caret => Some(BinaryOp::BitXor),
        TokenKind::Shl => Some(BinaryOp::Shl),
        TokenKind::Shr => Some(BinaryOp::Shr),
        TokenKind::KwAnd => Some(BinaryOp::And),
        TokenKind::KwOr => Some(BinaryOp::Or),
        TokenKind::QuestionQuestion => Some(BinaryOp::NullCoalesce),
        _ => None,
    }
}

fn prefix_op(kind: TokenKind) -> Option<UnaryOp> {
    match kind {
        TokenKind::Minus => Some(UnaryOp::Neg),
        TokenKind::KwNot => Some(UnaryOp::Not),
        TokenKind::Tilde => Some(UnaryOp::BitNot),
        TokenKind::Hash => Some(UnaryOp::Len),
        _ => None,
    }
}
