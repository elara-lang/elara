use super::cursor::Cursor;
use super::token::TokenKind;
use super::{ELARA_MAX_INTERP_DEPTH, Lexer};

impl<'a> Lexer<'a> {
    pub(super) fn scan_string(&mut self) -> Result<TokenKind, &'static str> {
        if self.cursor.peek() == Some(b'\'') {
            return scan_single_quoted_string(&mut self.cursor);
        }

        let is_triple = self.cursor.peek() == Some(b'"')
            && self.cursor.peek_next() == Some(b'"')
            && self.cursor.peek_at(2) == Some(b'"');

        if is_triple {
            self.cursor.advance_byte();
            self.cursor.advance_byte();
            self.cursor.advance_byte();
        } else {
            self.cursor.advance_byte();
        }

        self.scan_double_quoted_segment(true, is_triple)
    }

    pub(super) fn scan_double_quoted_segment(
        &mut self,
        is_start: bool,
        is_triple: bool,
    ) -> Result<TokenKind, &'static str> {
        while let Some(byte) = self.cursor.peek() {
            if is_triple {
                if byte == b'"'
                    && self.cursor.peek_next() == Some(b'"')
                    && self.cursor.peek_at(2) == Some(b'"')
                {
                    self.cursor.advance_byte();
                    self.cursor.advance_byte();
                    self.cursor.advance_byte();
                    return if is_start {
                        Ok(TokenKind::String)
                    } else {
                        self.interp_depth -= 1;
                        Ok(TokenKind::InterpEnd)
                    };
                }
            } else if byte == b'"' {
                self.cursor.advance_byte();
                return if is_start {
                    Ok(TokenKind::String)
                } else {
                    self.interp_depth -= 1;
                    Ok(TokenKind::InterpEnd)
                };
            } else if byte == b'\n' {
                return Err("Unterminated string literal");
            }

            if byte == b'{' {
                self.cursor.advance_byte();
                if is_start {
                    if self.interp_depth >= ELARA_MAX_INTERP_DEPTH {
                        return Err("Maximum string interpolation depth (16) exceeded");
                    }
                    self.brace_counters[self.interp_depth] = 0;
                    self.interp_is_triple[self.interp_depth] = is_triple;
                    self.interp_depth += 1;
                    return Ok(TokenKind::InterpStart);
                }
                self.brace_counters[self.interp_depth - 1] = 0;
                return Ok(TokenKind::InterpMid);
            }

            if byte == b'\\' {
                self.cursor.advance_byte();
                validate_escape(&mut self.cursor)?;
            } else {
                self.cursor.advance_byte();
            }
        }

        Err("Unterminated string literal")
    }
}

fn scan_single_quoted_string(cursor: &mut Cursor) -> Result<TokenKind, &'static str> {
    cursor.advance_byte();

    while let Some(byte) = cursor.peek() {
        match byte {
            b'\'' => {
                cursor.advance_byte();
                return Ok(TokenKind::String);
            }
            b'\\' => {
                cursor.advance_byte();
                let Some(escape) = cursor.peek() else {
                    return Err("Unterminated string literal");
                };
                cursor.advance_byte();
                if escape != b'\'' && escape != b'\\' {
                    return Err("Invalid string escape sequence");
                }
            }
            _ => cursor.advance_byte(),
        }
    }

    Err("Unterminated string literal")
}

fn validate_escape(cursor: &mut Cursor) -> Result<(), &'static str> {
    let Some(escape) = cursor.peek() else {
        return Err("Unterminated string literal");
    };
    cursor.advance_byte();

    match escape {
        b'"' | b'\\' | b'{' | b'}' | b'n' | b'r' | b't' | b'0' => Ok(()),
        b'x' => {
            for _ in 0..2 {
                let Some(digit) = cursor.peek() else {
                    return Err("Unterminated string literal");
                };
                if !digit.is_ascii_hexdigit() {
                    return Err("Invalid string escape sequence");
                }
                cursor.advance_byte();
            }
            Ok(())
        }
        b'u' => {
            let Some(open) = cursor.peek() else {
                return Err("Unterminated string literal");
            };
            if open != b'{' {
                return Err("Invalid string escape sequence");
            }
            cursor.advance_byte();

            let mut count = 0usize;
            let mut codepoint = 0u32;
            loop {
                let Some(digit) = cursor.peek() else {
                    return Err("Unterminated string literal");
                };
                cursor.advance_byte();
                if digit == b'}' {
                    break;
                }
                let Some(value) = hex_value(digit) else {
                    return Err("Invalid string escape sequence");
                };
                codepoint = (codepoint << 4) | u32::from(value);
                count += 1;
                if count > 6 {
                    return Err("Invalid string escape sequence");
                }
            }

            if count == 0 || char::from_u32(codepoint).is_none() {
                return Err("Invalid string escape sequence");
            }
            Ok(())
        }
        _ => Err("Invalid string escape sequence"),
    }
}

pub fn unescape_string<'a>(
    raw: &'a str,
    scratch: &'a mut Vec<u8>,
) -> Result<&'a [u8], &'static str> {
    let bytes = raw.as_bytes();
    if !bytes.contains(&b'\\') {
        return Ok(bytes);
    }

    scratch.clear();
    scratch.reserve(bytes.len());

    let mut i = 0;
    while i < bytes.len() {
        let byte = bytes[i];
        if byte != b'\\' {
            scratch.push(byte);
            i += 1;
            continue;
        }

        i += 1;
        if i >= bytes.len() {
            return Err("Invalid string escape sequence");
        }

        match bytes[i] {
            b'"' => {
                scratch.push(b'"');
                i += 1;
            }
            b'\'' => {
                scratch.push(b'\'');
                i += 1;
            }
            b'\\' => {
                scratch.push(b'\\');
                i += 1;
            }
            b'{' => {
                scratch.push(b'{');
                i += 1;
            }
            b'}' => {
                scratch.push(b'}');
                i += 1;
            }
            b'n' => {
                scratch.push(b'\n');
                i += 1;
            }
            b'r' => {
                scratch.push(b'\r');
                i += 1;
            }
            b't' => {
                scratch.push(b'\t');
                i += 1;
            }
            b'0' => {
                scratch.push(0);
                i += 1;
            }
            b'x' => {
                i += 1;
                if i + 2 > bytes.len() {
                    return Err("Invalid string escape sequence");
                }
                let hi = hex_value(bytes[i]).ok_or("Invalid string escape sequence")?;
                let lo = hex_value(bytes[i + 1]).ok_or("Invalid string escape sequence")?;
                scratch.push((hi << 4) | lo);
                i += 2;
            }
            b'u' => {
                i += 1;
                if i >= bytes.len() || bytes[i] != b'{' {
                    return Err("Invalid string escape sequence");
                }
                i += 1;
                let hex_start = i;
                let mut codepoint = 0u32;
                while i < bytes.len() && bytes[i] != b'}' {
                    let digit = hex_value(bytes[i]).ok_or("Invalid string escape sequence")?;
                    codepoint = (codepoint << 4) | u32::from(digit);
                    i += 1;
                    if i - hex_start > 6 {
                        return Err("Invalid string escape sequence");
                    }
                }
                if i == hex_start || i >= bytes.len() || bytes[i] != b'}' {
                    return Err("Invalid string escape sequence");
                }
                i += 1;
                let ch = char::from_u32(codepoint).ok_or("Invalid string escape sequence")?;
                let mut utf8_buf = [0u8; 4];
                let encoded = ch.encode_utf8(&mut utf8_buf);
                scratch.extend_from_slice(encoded.as_bytes());
            }
            _ => return Err("Invalid string escape sequence"),
        }
    }

    Ok(scratch.as_slice())
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}
