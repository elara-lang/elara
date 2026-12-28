use super::cursor::Cursor;
use super::token::TokenKind;

pub(crate) fn scan_operator(cursor: &mut Cursor) -> Option<Result<TokenKind, &'static str>> {
    let byte = cursor.peek()?;
    let next = cursor.peek_next();
    let third = cursor.peek_at(2);

    let (kind, consumed) = match byte {
        b'(' => (TokenKind::LParen, 1),
        b')' => (TokenKind::RParen, 1),
        b'{' => (TokenKind::LBrace, 1),
        b'}' => (TokenKind::RBrace, 1),
        b'[' => (TokenKind::LBracket, 1),
        b']' => (TokenKind::RBracket, 1),
        b',' => (TokenKind::Comma, 1),
        b'.' => match (next, third) {
            (Some(b'.'), Some(b'.')) => (TokenKind::Ellipsis, 3),
            (Some(b'.'), Some(b'=')) => (TokenKind::DotDotEq, 3),
            (Some(b'.'), _) => (TokenKind::DotDot, 2),
            _ => (TokenKind::Dot, 1),
        },
        b':' => (TokenKind::Colon, 1),
        b';' => (TokenKind::Semicolon, 1),
        b'?' => {
            if next == Some(b'?') {
                (TokenKind::QuestionQuestion, 2)
            } else {
                (TokenKind::Question, 1)
            }
        }
        b'-' => match next {
            Some(b'>') => (TokenKind::Arrow, 2),
            Some(b'=') => (TokenKind::MinusAssign, 2),
            _ => (TokenKind::Minus, 1),
        },
        b'=' => match next {
            Some(b'>') => (TokenKind::FatArrow, 2),
            Some(b'=') => (TokenKind::Eq, 2),
            _ => (TokenKind::Assign, 1),
        },
        b'+' => match next {
            Some(b'=') => (TokenKind::PlusAssign, 2),
            _ => (TokenKind::Plus, 1),
        },
        b'*' => match (next, third) {
            (Some(b'*'), Some(b'=')) => (TokenKind::StarStarAssign, 3),
            (Some(b'*'), _) => (TokenKind::StarStar, 2),
            (Some(b'='), _) => (TokenKind::StarAssign, 2),
            _ => (TokenKind::Star, 1),
        },
        b'/' => {
            if next == Some(b'=') {
                (TokenKind::SlashAssign, 2)
            } else {
                (TokenKind::Slash, 1)
            }
        }
        b'%' => {
            if next == Some(b'=') {
                (TokenKind::PercentAssign, 2)
            } else {
                (TokenKind::Percent, 1)
            }
        }
        b'<' => match (next, third) {
            (Some(b'<'), Some(b'=')) => (TokenKind::ShlAssign, 3),
            (Some(b'<'), _) => (TokenKind::Shl, 2),
            (Some(b'='), _) => (TokenKind::Le, 2),
            _ => (TokenKind::Lt, 1),
        },
        b'>' => match (next, third) {
            (Some(b'>'), Some(b'=')) => (TokenKind::ShrAssign, 3),
            (Some(b'>'), _) => (TokenKind::Shr, 2),
            (Some(b'='), _) => (TokenKind::Ge, 2),
            _ => (TokenKind::Gt, 1),
        },
        b'&' => {
            if next == Some(b'&') {
                consume(cursor, 2);
                return Some(Err("Use 'and'/'or' instead of '&&'/'||'"));
            }
            if next == Some(b'=') {
                (TokenKind::AmpAssign, 2)
            } else {
                (TokenKind::Amp, 1)
            }
        }
        b'|' => {
            if next == Some(b'|') {
                consume(cursor, 2);
                return Some(Err("Use 'and'/'or' instead of '&&'/'||'"));
            }
            if next == Some(b'=') {
                (TokenKind::PipeAssign, 2)
            } else {
                (TokenKind::Pipe, 1)
            }
        }
        b'^' => {
            if next == Some(b'=') {
                (TokenKind::CaretAssign, 2)
            } else {
                (TokenKind::Caret, 1)
            }
        }
        b'~' => {
            if next == Some(b'=') {
                consume(cursor, 2);
                return Some(Err("Invalid operator '~='; use '!=' for inequality"));
            }
            (TokenKind::Tilde, 1)
        }
        b'!' => {
            if next == Some(b'=') {
                (TokenKind::Ne, 2)
            } else {
                return None;
            }
        }
        b'#' => (TokenKind::Hash, 1),
        _ => return None,
    };

    consume(cursor, consumed);
    Some(Ok(kind))
}

fn consume(cursor: &mut Cursor, count: usize) {
    for _ in 0..count {
        cursor.advance_byte();
    }
}
