mod lexer_cases;

#[test]
fn lexer_skips_utf8_bom_shebang_and_tracks_lines_and_columns() {
    lexer_cases::core::lexer_skips_utf8_bom_shebang_and_tracks_lines_and_columns();
}

#[test]
fn lexer_handles_nested_block_comments_and_rejects_tilde_eq_and_logical_symbols() {
    lexer_cases::core::lexer_handles_nested_block_comments_and_rejects_tilde_eq_and_logical_symbols(
    );
}

#[test]
fn lexer_emits_newline_tokens_and_next_significant_token_skips_them() {
    lexer_cases::core::lexer_emits_newline_tokens_and_next_significant_token_skips_them();
}
