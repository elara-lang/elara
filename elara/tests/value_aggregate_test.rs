mod value_cases;

#[test]
fn invalid_table_keys_reject_nil_nan_struct_enum_and_tuple() {
    value_cases::aggregate::invalid_table_keys_reject_nil_nan_struct_enum_and_tuple();
}
