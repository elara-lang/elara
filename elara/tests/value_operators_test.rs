mod value_cases;

#[test]
fn operator_semantics_table_matches_int_float_string_and_metamethod_rules() {
    value_cases::operators::check_native_operators();
    value_cases::operators_meta::check_operator_metamethods();
}
