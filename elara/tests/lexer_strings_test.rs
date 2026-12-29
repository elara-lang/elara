mod lexer_cases;

#[test]
fn lexer_tokenizes_double_triple_and_raw_strings_with_nested_interpolation() {
    lexer_cases::strings::lexer_tokenizes_double_triple_and_raw_strings_with_nested_interpolation();
}

#[test]
fn unescape_string_returns_zero_copy_slice_when_no_backslash_is_present() {
    lexer_cases::strings::unescape_string_returns_zero_copy_slice_when_no_backslash_is_present();
}
