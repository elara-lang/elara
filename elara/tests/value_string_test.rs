mod value_cases;

#[test]
fn dual_tier_strings_intern_short_strings_and_lazily_hash_long_strings() {
    value_cases::string::dual_tier_strings_intern_short_strings_and_lazily_hash_long_strings();
}
