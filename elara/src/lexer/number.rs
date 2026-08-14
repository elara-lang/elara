use super::cursor::Cursor;
use super::token::TokenKind;

const OUT_OF_RANGE: &str = "Integer literal out of range";

pub(crate) fn scan_number(cursor: &mut Cursor) -> Result<TokenKind, &'static str> {
    if let Some(result) = scan_prefixed(cursor) {
        return result;
    }

    let mut is_float = false;
    scan_digits(cursor, 10);

    if cursor.peek() == Some(b'.') && cursor.peek_next() != Some(b'.') {
        is_float = true;
        cursor.advance_byte();
        scan_digits(cursor, 10);
    }

    if matches!(cursor.peek(), Some(b'e' | b'E')) && exponent_starts(cursor) {
        is_float = true;
        cursor.advance_byte();
        if matches!(cursor.peek(), Some(b'+' | b'-')) {
            cursor.advance_byte();
        }
        scan_digits(cursor, 10);
    }

    if is_float {
        Ok(TokenKind::Float)
    } else {
        validate_int(cursor.slice_from_start(), 10, 0)
    }
}

fn scan_prefixed(cursor: &mut Cursor) -> Option<Result<TokenKind, &'static str>> {
    let radix = match (cursor.peek(), cursor.peek_next()) {
        (Some(b'0'), Some(b'x' | b'X')) if is_digit(cursor.peek_at(2), 16) => 16,
        (Some(b'0'), Some(b'b' | b'B')) if is_digit(cursor.peek_at(2), 2) => 2,
        (Some(b'0'), Some(b'o' | b'O')) if is_digit(cursor.peek_at(2), 8) => 8,
        _ => return None,
    };

    cursor.advance_byte();
    cursor.advance_byte();
    scan_digits(cursor, radix);
    Some(validate_int(cursor.slice_from_start(), radix, 2))
}

fn scan_digits(cursor: &mut Cursor, radix: u32) {
    while let Some(byte) = cursor.peek() {
        if byte == b'_' || is_digit(Some(byte), radix) {
            cursor.advance_byte();
        } else {
            break;
        }
    }
}

fn exponent_starts(cursor: &Cursor) -> bool {
    matches!(
        (cursor.peek_next(), cursor.peek_at(2)),
        (Some(b'0'..=b'9'), _) | (Some(b'+' | b'-'), Some(b'0'..=b'9'))
    )
}

fn validate_int(lexeme: &str, radix: u32, prefix_len: usize) -> Result<TokenKind, &'static str> {
    let mut value: u64 = 0;
    let max = i64::MAX as u64;
    let mut saw_digit = false;

    for &byte in &lexeme.as_bytes()[prefix_len..] {
        if byte == b'_' {
            continue;
        }
        let Some(digit) = digit_value(byte) else {
            return Err(OUT_OF_RANGE);
        };
        if digit >= radix as u64 {
            return Err(OUT_OF_RANGE);
        }
        saw_digit = true;
        value = value
            .checked_mul(radix as u64)
            .and_then(|value| value.checked_add(digit))
            .ok_or(OUT_OF_RANGE)?;
        if value > max {
            return Err(OUT_OF_RANGE);
        }
    }

    if !saw_digit {
        return Err(OUT_OF_RANGE);
    }
    Ok(TokenKind::Int)
}

fn is_digit(byte: Option<u8>, radix: u32) -> bool {
    byte.and_then(digit_value)
        .is_some_and(|digit| digit < radix as u64)
}

fn digit_value(byte: u8) -> Option<u64> {
    match byte {
        b'0'..=b'9' => Some((byte - b'0') as u64),
        b'a'..=b'f' => Some((byte - b'a' + 10) as u64),
        b'A'..=b'F' => Some((byte - b'A' + 10) as u64),
        _ => None,
    }
}
