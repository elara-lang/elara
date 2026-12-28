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

pub struct Lexer<'a> {
    cursor: Cursor<'a>,
    skip_newlines: bool,
}

impl<'a> Lexer<'a> {
    pub fn new(source: &'a str) -> Self {
        Self {
            cursor: Cursor::new(source),
            skip_newlines: false,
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
            return match number::scan_number(&mut self.cursor) {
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
            };
        }

        if byte == b'"' || byte == b'\'' {
            return match string::scan_string(&mut self.cursor) {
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
