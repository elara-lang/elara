mod value_cases;

#[test]
fn table_literals_computed_keys_nil_deletion_frozen_tables_and_key_validation() {
    value_cases::table::table_literals_computed_keys_nil_deletion_frozen_tables_and_key_validation(
    );
    value_cases::table_meta::check_table_metatables_and_equality();
}
