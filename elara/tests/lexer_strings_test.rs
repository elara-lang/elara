use elara::lexer::{Lexer, TokenKind, unescape_string};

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
