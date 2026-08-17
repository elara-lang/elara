use elara::lexer::{Lexer, TokenKind, unescape_string};

#[test]
fn lexer_skips_utf8_bom_shebang_and_tracks_lines_and_columns() {
    let source = "\u{FEFF}#!/usr/bin/env elara\n// c\n  \n";
    let mut lexer = Lexer::new(source);

    let first_newline = lexer.next_token();
    assert_eq!(first_newline.kind, TokenKind::Newline);
    assert_eq!((first_newline.line, first_newline.column), (2, 5));

    let second_newline = lexer.next_token();
    assert_eq!(second_newline.kind, TokenKind::Newline);
    assert_eq!((second_newline.line, second_newline.column), (3, 3));

    let eof = lexer.next_token();
    assert_eq!(eof.kind, TokenKind::Eof);
    assert_eq!((eof.line, eof.column), (4, 1));

    let mut plain = Lexer::new("#!/usr/bin/env elara\n\n");
    let first_newline = plain.next_token();
    assert_eq!(first_newline.kind, TokenKind::Newline);
    assert_eq!((first_newline.line, first_newline.column), (2, 1));
    let eof = plain.next_token();
    assert_eq!(eof.kind, TokenKind::Eof);
    assert_eq!((eof.line, eof.column), (3, 1));
}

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
fn lexer_tokenizes_double_triple_and_raw_strings_with_nested_interpolation() {
    let source = r#""hello \"world\" \{x\}" 'raw {not} \'ok\'' """line1
line2""" "#;
    let mut lexer = Lexer::new(source);
    let expected = [
        (TokenKind::String, r#""hello \"world\" \{x\}""#),
        (TokenKind::String, r#"'raw {not} \'ok\''"#),
        (TokenKind::String, "\"\"\"line1\nline2\"\"\""),
    ];
    for (kind, lexeme) in expected {
        let token = lexer.next_token();
        assert_eq!(token.kind, kind);
        assert_eq!(token.lexeme, lexeme);
    }
    assert_eq!(lexer.next_token().kind, TokenKind::Eof);

    for (source, message) in [
        (r#""\q""#, "Invalid string escape sequence"),
        (r#""\x4G""#, "Invalid string escape sequence"),
        (r#""\u{110000}""#, "Invalid string escape sequence"),
        ("\"unclosed\n\"", "Unterminated string literal"),
        ("\"\"\"unclosed", "Unterminated string literal"),
        ("'unclosed", "Unterminated string literal"),
    ] {
        let mut lexer = Lexer::new(source);
        let token = lexer.next_token();
        assert_eq!(token.kind, TokenKind::Error, "source={source}");
        assert_eq!(token.lexeme, message, "source={source}");
    }

    let interp_source = r#""user: { {name: "ada ({1 + 2})"} }, status: {"""ok: {flag}"""}!""#;
    let mut lexer = Lexer::new(interp_source);
    let expected = [
        (TokenKind::InterpStart, "\"user: {"),
        (TokenKind::LBrace, "{"),
        (TokenKind::Ident, "name"),
        (TokenKind::Colon, ":"),
        (TokenKind::InterpStart, "\"ada ({"),
        (TokenKind::Int, "1"),
        (TokenKind::Plus, "+"),
        (TokenKind::Int, "2"),
        (TokenKind::InterpEnd, "})\""),
        (TokenKind::RBrace, "}"),
        (TokenKind::InterpMid, "}, status: {"),
        (TokenKind::InterpStart, "\"\"\"ok: {"),
        (TokenKind::Ident, "flag"),
        (TokenKind::InterpEnd, "}\"\"\""),
        (TokenKind::InterpEnd, "}!\""),
    ];
    for (kind, lexeme) in expected {
        let token = lexer.next_token();
        assert_eq!(token.kind, kind);
        assert_eq!(token.lexeme, lexeme);
    }
    assert_eq!(lexer.next_token().kind, TokenKind::Eof);

    let mut unclosed = Lexer::new("\"a {1");
    assert_eq!(unclosed.next_token().kind, TokenKind::InterpStart);
    assert_eq!(unclosed.next_token().kind, TokenKind::Int);
    let error = unclosed.next_token();
    assert_eq!(error.kind, TokenKind::Error);
    assert_eq!(error.lexeme, "Unterminated string literal");

    let mut deep = String::new();
    for _ in 0..17 {
        deep.push_str("\"{");
    }
    deep.push('1');
    for _ in 0..17 {
        deep.push_str("}\"");
    }
    let mut deep_lexer = Lexer::new(&deep);
    let mut saw_depth_error = false;
    loop {
        let token = deep_lexer.next_token();
        if token.kind == TokenKind::Error {
            assert_eq!(
                token.lexeme,
                "Maximum string interpolation depth (16) exceeded"
            );
            saw_depth_error = true;
            break;
        }
        if token.kind == TokenKind::Eof {
            break;
        }
    }
    assert!(saw_depth_error);
}

#[test]
fn unescape_string_returns_zero_copy_slice_when_no_backslash_is_present() {
    let raw = "hello world without escapes";
    let mut scratch = Vec::new();
    let res = unescape_string(raw, &mut scratch).expect("should succeed");
    assert_eq!(res.as_ptr(), raw.as_bytes().as_ptr());
    assert_eq!(scratch.capacity(), 0);

    let escaped = r#"a\"b\\c\{d\}e\nf\rg\th\0i\x41\u{03BB}\u{1F680}"#;
    let unescaped = unescape_string(escaped, &mut scratch).expect("valid escapes");
    assert_eq!(
        unescaped,
        "a\"b\\c{d}e\nf\rg\th\0iA\u{03BB}\u{1F680}".as_bytes()
    );

    for invalid in [r"\q", r"\x4G", r"\u{110000}", r"\u{}", r"tail\"] {
        assert_eq!(
            unescape_string(invalid, &mut scratch),
            Err("Invalid string escape sequence")
        );
    }
}

#[test]
fn lexer_handles_nested_block_comments_and_rejects_tilde_eq_and_logical_symbols() {
    let mut lexer = Lexer::new("/* outer /* inner */ outer */\n// line\n");
    assert_eq!(lexer.next_token().kind, TokenKind::Newline);
    assert_eq!(lexer.next_token().kind, TokenKind::Newline);
    assert_eq!(lexer.next_token().kind, TokenKind::Eof);

    let mut unterminated = Lexer::new("/* outer /* inner */");
    let token = unterminated.next_token();
    assert_eq!(token.kind, TokenKind::Error);
    assert_eq!(token.lexeme, "Unterminated block comment");

    let mut tilde_eq = Lexer::new("~=");
    let token = tilde_eq.next_token();
    assert_eq!(token.kind, TokenKind::Error);
    assert_eq!(
        token.lexeme,
        "Invalid operator '~='; use '!=' for inequality"
    );
    assert_eq!(tilde_eq.next_token().kind, TokenKind::Eof);

    for source in ["&&", "||"] {
        let mut lexer = Lexer::new(source);
        let token = lexer.next_token();
        assert_eq!(token.kind, TokenKind::Error);
        assert_eq!(token.lexeme, "Use 'and'/'or' instead of '&&'/'||'");
    }

    let source = "( ) { } [ ] , . .. ..= ... : ; ? -> => = + - * / % ** += -= *= /= %= **= == != < <= > >= & | ^ ~ << >> &= |= ^= <<= >>= ?? #";
    let mut operators = Lexer::new(source);
    let expected = [
        TokenKind::LParen,
        TokenKind::RParen,
        TokenKind::LBrace,
        TokenKind::RBrace,
        TokenKind::LBracket,
        TokenKind::RBracket,
        TokenKind::Comma,
        TokenKind::Dot,
        TokenKind::DotDot,
        TokenKind::DotDotEq,
        TokenKind::Ellipsis,
        TokenKind::Colon,
        TokenKind::Semicolon,
        TokenKind::Question,
        TokenKind::Arrow,
        TokenKind::FatArrow,
        TokenKind::Assign,
        TokenKind::Plus,
        TokenKind::Minus,
        TokenKind::Star,
        TokenKind::Slash,
        TokenKind::Percent,
        TokenKind::StarStar,
        TokenKind::PlusAssign,
        TokenKind::MinusAssign,
        TokenKind::StarAssign,
        TokenKind::SlashAssign,
        TokenKind::PercentAssign,
        TokenKind::StarStarAssign,
        TokenKind::Eq,
        TokenKind::Ne,
        TokenKind::Lt,
        TokenKind::Le,
        TokenKind::Gt,
        TokenKind::Ge,
        TokenKind::Amp,
        TokenKind::Pipe,
        TokenKind::Caret,
        TokenKind::Tilde,
        TokenKind::Shl,
        TokenKind::Shr,
        TokenKind::AmpAssign,
        TokenKind::PipeAssign,
        TokenKind::CaretAssign,
        TokenKind::ShlAssign,
        TokenKind::ShrAssign,
        TokenKind::QuestionQuestion,
        TokenKind::Hash,
    ];
    for kind in expected {
        let token = operators.next_token();
        assert_eq!(token.kind, kind, "source={source}");
    }
    assert_eq!(operators.next_token().kind, TokenKind::Eof);

    let mut invalid = Lexer::new("!@");
    for _ in 0..2 {
        let token = invalid.next_token();
        assert_eq!(token.kind, TokenKind::Error);
        assert_eq!(token.lexeme, "Unexpected character");
    }
    assert_eq!(invalid.next_token().kind, TokenKind::Eof);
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

#[test]
fn lexer_emits_newline_tokens_and_next_significant_token_skips_them() {
    let mut lexer = Lexer::new(" \n\n\t\r\n");

    let first = lexer.next_token();
    assert_eq!(first.kind, TokenKind::Newline);
    assert_eq!((first.line, first.column), (1, 2));

    let second = lexer.next_token();
    assert_eq!(second.kind, TokenKind::Newline);
    assert_eq!((second.line, second.column), (2, 1));

    let third = lexer.next_token();
    assert_eq!(third.kind, TokenKind::Newline);
    assert_eq!((third.line, third.column), (3, 3));

    let eof = lexer.next_token();
    assert_eq!(eof.kind, TokenKind::Eof);
    assert_eq!((eof.line, eof.column), (4, 1));

    let mut significant = Lexer::new("\n\n@\n");
    let token = significant.next_significant_token();
    assert_eq!(token.kind, TokenKind::Error);
    assert_eq!(token.lexeme, "Unexpected character");
    assert_eq!((token.line, token.column), (3, 1));

    let mut suppressed = Lexer::new("\n\n\n");
    suppressed.set_skip_newlines(true);
    assert_eq!(suppressed.next_token().kind, TokenKind::Eof);
}
