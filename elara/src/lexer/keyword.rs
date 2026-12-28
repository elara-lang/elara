use super::token::TokenKind;

pub(crate) fn keyword_kind(lexeme: &str) -> Option<TokenKind> {
    let bytes = lexeme.as_bytes();
    let first = *bytes.first()?;

    match (bytes.len(), first) {
        (3, b'a') if lexeme == "and" => Some(TokenKind::KwAnd),
        (2, b'a') if lexeme == "as" => Some(TokenKind::KwAs),
        (5, b'b') if lexeme == "break" => Some(TokenKind::KwBreak),
        (5, b'c') if lexeme == "const" => Some(TokenKind::KwConst),
        (8, b'c') if lexeme == "continue" => Some(TokenKind::KwContinue),
        (5, b'd') if lexeme == "defer" => Some(TokenKind::KwDefer),
        (4, b'e') if lexeme == "else" => Some(TokenKind::KwElse),
        (4, b'e') if lexeme == "enum" => Some(TokenKind::KwEnum),
        (6, b'e') if lexeme == "export" => Some(TokenKind::KwExport),
        (5, b'f') if lexeme == "false" => Some(TokenKind::KwFalse),
        (2, b'f') if lexeme == "fn" => Some(TokenKind::KwFn),
        (3, b'f') if lexeme == "for" => Some(TokenKind::KwFor),
        (2, b'i') if lexeme == "if" => Some(TokenKind::KwIf),
        (6, b'i') if lexeme == "import" => Some(TokenKind::KwImport),
        (2, b'i') if lexeme == "in" => Some(TokenKind::KwIn),
        (3, b'l') if lexeme == "let" => Some(TokenKind::KwLet),
        (4, b'l') if lexeme == "loop" => Some(TokenKind::KwLoop),
        (5, b'm') if lexeme == "match" => Some(TokenKind::KwMatch),
        (3, b'n') if lexeme == "nil" => Some(TokenKind::KwNil),
        (3, b'n') if lexeme == "not" => Some(TokenKind::KwNot),
        (2, b'o') if lexeme == "or" => Some(TokenKind::KwOr),
        (6, b'r') if lexeme == "return" => Some(TokenKind::KwReturn),
        (4, b's') if lexeme == "self" => Some(TokenKind::KwSelf),
        (6, b's') if lexeme == "struct" => Some(TokenKind::KwStruct),
        (4, b't') if lexeme == "true" => Some(TokenKind::KwTrue),
        (4, b't') if lexeme == "type" => Some(TokenKind::KwType),
        (3, b'v') if lexeme == "var" => Some(TokenKind::KwVar),
        (5, b'w') if lexeme == "while" => Some(TokenKind::KwWhile),
        (5, b'y') if lexeme == "yield" => Some(TokenKind::KwYield),
        _ => None,
    }
}
