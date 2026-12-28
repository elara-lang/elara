mod cursor;
mod keyword;
mod number;
mod operators;
mod string;
pub mod token;

use cursor::Cursor;
pub use string::unescape_string;
pub use token::{Token, TokenKind};

pub const ELARA_MAX_IDENT_LEN: usize = 255;
pub const ELARA_MAX_INTERP_DEPTH: usize = 16;

#[derive(Clone)]
pub struct Lexer<'a> {
    pub(super) cursor: Cursor<'a>,
    skip_newlines: bool,
    pub(super) interp_depth: usize,
    pub(super) brace_counters: [u32; ELARA_MAX_INTERP_DEPTH],
    pub(super) interp_is_triple: [bool; ELARA_MAX_INTERP_DEPTH],
}

impl<'a> Lexer<'a> {
    pub fn new(source: &'a str) -> Self {
        Self {
            cursor: Cursor::new(source),
            skip_newlines: false,
            interp_depth: 0,
            brace_counters: [0; ELARA_MAX_INTERP_DEPTH],
            interp_is_triple: [false; ELARA_MAX_INTERP_DEPTH],
        }
    }

    pub fn next_token(&mut self) -> Token<'a> {
        if let Err((message, line, column)) = self.skip_trivia() {
            return Token {
                kind: TokenKind::Error,
                lexeme: message,
                line,
                column,
            };
        }

        let line = self.cursor.line;
        let column = self.cursor.column;
        self.cursor.start = self.cursor.current;

        let Some(byte) = self.cursor.peek() else {
            if self.interp_depth > 0 {
                self.interp_depth = 0;
                return Token {
                    kind: TokenKind::Error,
                    lexeme: "Unterminated string literal",
                    line,
                    column,
                };
            }
            return Token {
                kind: TokenKind::Eof,
                lexeme: self.cursor.slice_from_start(),
                line,
                column,
            };
        };

        if byte == b'\n' {
            self.cursor.advance_byte();
            return Token {
                kind: TokenKind::Newline,
                lexeme: self.cursor.slice_from_start(),
                line,
                column,
            };
        }

        if byte.is_ascii_alphabetic() || byte == b'_' {
            while let Some(next) = self.cursor.peek() {
                if next.is_ascii_alphanumeric() || next == b'_' {
                    self.cursor.advance_byte();
                } else {
                    break;
                }
            }
            let lexeme = self.cursor.slice_from_start();
            if lexeme.len() > ELARA_MAX_IDENT_LEN {
                return Token {
                    kind: TokenKind::Error,
                    lexeme: "Identifier exceeds maximum length of 255 bytes",
                    line,
                    column,
                };
            }
            let kind = keyword::keyword_kind(lexeme).unwrap_or(TokenKind::Ident);
            return Token {
                kind,
                lexeme,
                line,
                column,
            };
        }

        if byte.is_ascii_digit() {
            let result = number::scan_number(&mut self.cursor);
            return self.finish_scan(result, line, column);
        }

        if byte == b'"' || byte == b'\'' {
            let result = self.scan_string();
            return self.finish_scan(result, line, column);
        }

        if byte == b'{' {
            if self.interp_depth > 0 {
                let idx = self.interp_depth - 1;
                self.brace_counters[idx] = self.brace_counters[idx].saturating_add(1);
            }
            self.cursor.advance_byte();
            return Token {
                kind: TokenKind::LBrace,
                lexeme: self.cursor.slice_from_start(),
                line,
                column,
            };
        }

        if byte == b'}' {
            if self.interp_depth > 0 {
                let idx = self.interp_depth - 1;
                if self.brace_counters[idx] > 0 {
                    self.brace_counters[idx] -= 1;
                    self.cursor.advance_byte();
                    return Token {
                        kind: TokenKind::RBrace,
                        lexeme: self.cursor.slice_from_start(),
                        line,
                        column,
                    };
                }
                self.cursor.advance_byte();
                let is_triple = self.interp_is_triple[idx];
                let result = self.scan_double_quoted_segment(false, is_triple);
                return self.finish_scan(result, line, column);
            }
            self.cursor.advance_byte();
            return Token {
                kind: TokenKind::RBrace,
                lexeme: self.cursor.slice_from_start(),
                line,
                column,
            };
        }

        match operators::scan_operator(&mut self.cursor) {
            Some(Ok(kind)) => Token {
                kind,
                lexeme: self.cursor.slice_from_start(),
                line,
                column,
            },
            Some(Err(message)) => Token {
                kind: TokenKind::Error,
                lexeme: message,
                line,
                column,
            },
            None => {
                self.cursor.advance_char();
                Token {
                    kind: TokenKind::Error,
                    lexeme: "Unexpected character",
                    line,
                    column,
                }
            }
        }
    }

    pub fn next_significant_token(&mut self) -> Token<'a> {
        loop {
            let token = self.next_token();
            if token.kind != TokenKind::Newline {
                return token;
            }
        }
    }

    pub fn set_skip_newlines(&mut self, skip: bool) {
        self.skip_newlines = skip;
    }

    fn finish_scan(
        &self,
        result: Result<TokenKind, &'static str>,
        line: u32,
        column: u32,
    ) -> Token<'a> {
        match result {
            Ok(kind) => Token {
                kind,
                lexeme: self.cursor.slice_from_start(),
                line,
                column,
            },
            Err(message) => Token {
                kind: TokenKind::Error,
                lexeme: message,
                line,
                column,
            },
        }
    }

    fn skip_trivia(&mut self) -> Result<(), (&'static str, u32, u32)> {
        loop {
            match self.cursor.peek() {
                None => return Ok(()),
                Some(b' ') | Some(b'\t') | Some(b'\r') => self.cursor.advance_byte(),
                Some(b'/') if self.cursor.peek_next() == Some(b'/') => {
                    self.cursor.advance_byte();
                    self.cursor.advance_byte();
                    while let Some(byte) = self.cursor.peek() {
                        if byte == b'\n' {
                            break;
                        }
                        self.cursor.advance_byte();
                    }
                }
                Some(b'/') if self.cursor.peek_next() == Some(b'*') => {
                    let line = self.cursor.line;
                    let column = self.cursor.column;
                    self.cursor.advance_byte();
                    self.cursor.advance_byte();
                    let mut depth = 1u32;
                    while depth > 0 {
                        match (self.cursor.peek(), self.cursor.peek_next()) {
                            (Some(b'/'), Some(b'*')) => {
                                self.cursor.advance_byte();
                                self.cursor.advance_byte();
                                depth += 1;
                            }
                            (Some(b'*'), Some(b'/')) => {
                                self.cursor.advance_byte();
                                self.cursor.advance_byte();
                                depth -= 1;
                            }
                            (Some(_), _) => self.cursor.advance_byte(),
                            (None, _) => {
                                return Err(("Unterminated block comment", line, column));
                            }
                        }
                    }
                }
                Some(b'\n') if self.skip_newlines => self.cursor.advance_byte(),
                Some(_) => return Ok(()),
            }
        }
    }
}
