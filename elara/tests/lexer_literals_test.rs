use elara::lexer::{Lexer, TokenKind};

#[test]
fn lexer_scans_numbers_with_underscores_and_keeps_range_dots_separate() {
    let mut integers = Lexer::new("42 1_000_000 0xFF_00 0b1010_0101 0o755 9223372036854775807");
    for (kind, lexeme) in [
        (TokenKind::Int, "42"),
        (TokenKind::Int, "1_000_000"),
        (TokenKind::Int, "0xFF_00"),
        (TokenKind::Int, "0b1010_0101"),
        (TokenKind::Int, "0o755"),
        (TokenKind::Int, "9223372036854775807"),
    ] {
        let token = integers.next_token();
        assert_eq!(token.kind, kind);
        assert_eq!(token.lexeme, lexeme);
    }
    assert_eq!(integers.next_token().kind, TokenKind::Eof);

    let mut floats = Lexer::new("3.14159 1e-9 2.5E+12 1.5e3 10e2");
    for (kind, lexeme) in [
        (TokenKind::Float, "3.14159"),
        (TokenKind::Float, "1e-9"),
        (TokenKind::Float, "2.5E+12"),
        (TokenKind::Float, "1.5e3"),
        (TokenKind::Float, "10e2"),
    ] {
        let token = floats.next_token();
        assert_eq!(token.kind, kind);
        assert_eq!(token.lexeme, lexeme);
    }
    assert_eq!(floats.next_token().kind, TokenKind::Eof);

    let mut range = Lexer::new("1..10");
    let start = range.next_token();
    assert_eq!(start.kind, TokenKind::Int);
    assert_eq!(start.lexeme, "1");
    let dots = range.next_token();
    assert_eq!(dots.kind, TokenKind::DotDot);
    assert_eq!(dots.lexeme, "..");
    let end = range.next_token();
    assert_eq!(end.kind, TokenKind::Int);
    assert_eq!(end.lexeme, "10");
    assert_eq!(range.next_token().kind, TokenKind::Eof);

    for invalid in ["9223372036854775808", "0x8000000000000000"] {
        let mut lexer = Lexer::new(invalid);
        let token = lexer.next_token();
        assert_eq!(token.kind, TokenKind::Error);
        assert_eq!(token.lexeme, "Integer literal out of range");
        assert_eq!(lexer.next_token().kind, TokenKind::Eof);
    }
}

#[test]
fn lexer_scans_all_29_keywords_and_rejects_overlong_identifiers() {
    let source = "and as break const continue defer else enum export false fn for if import in let loop match nil not or return self struct true type var while yield";
    let mut lexer = Lexer::new(source);
    let expected = [
        TokenKind::KwAnd,
        TokenKind::KwAs,
        TokenKind::KwBreak,
        TokenKind::KwConst,
        TokenKind::KwContinue,
        TokenKind::KwDefer,
        TokenKind::KwElse,
        TokenKind::KwEnum,
        TokenKind::KwExport,
        TokenKind::KwFalse,
        TokenKind::KwFn,
        TokenKind::KwFor,
        TokenKind::KwIf,
        TokenKind::KwImport,
        TokenKind::KwIn,
        TokenKind::KwLet,
        TokenKind::KwLoop,
        TokenKind::KwMatch,
        TokenKind::KwNil,
        TokenKind::KwNot,
        TokenKind::KwOr,
        TokenKind::KwReturn,
        TokenKind::KwSelf,
        TokenKind::KwStruct,
        TokenKind::KwTrue,
        TokenKind::KwType,
        TokenKind::KwVar,
        TokenKind::KwWhile,
        TokenKind::KwYield,
    ];
    for kind in expected {
        assert_eq!(lexer.next_token().kind, kind);
    }
    assert_eq!(lexer.next_token().kind, TokenKind::Eof);

    let mut identifiers = Lexer::new("int any Foo _x a1 andx if_");
    for expected in ["int", "any", "Foo", "_x", "a1", "andx", "if_"] {
        let token = identifiers.next_token();
        assert_eq!(token.kind, TokenKind::Ident);
        assert_eq!(token.lexeme, expected);
    }

    let max_ident = "a".repeat(255);
    let mut accepted = Lexer::new(&max_ident);
    let token = accepted.next_token();
    assert_eq!(token.kind, TokenKind::Ident);
    assert_eq!(token.lexeme, max_ident);

    let too_long = "a".repeat(256);
    let mut rejected = Lexer::new(&too_long);
    let token = rejected.next_token();
    assert_eq!(token.kind, TokenKind::Error);
    assert_eq!(
        token.lexeme,
        "Identifier exceeds maximum length of 255 bytes"
    );
}
