mod lexer_cases;

#[test]
fn lexer_scans_numbers_with_underscores_and_keeps_range_dots_separate() {
    lexer_cases::literals::lexer_scans_numbers_with_underscores_and_keeps_range_dots_separate();
}

#[test]
fn lexer_scans_all_29_keywords_and_rejects_overlong_identifiers() {
    lexer_cases::literals::lexer_scans_all_29_keywords_and_rejects_overlong_identifiers();
}
