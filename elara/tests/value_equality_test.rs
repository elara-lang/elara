mod value_cases;

#[test]
fn numeric_equality_and_splitmix64_hashing_unify_i48_boxed_i64_and_f64() {
    value_cases::equality::numeric_equality_and_splitmix64_hashing_unify_i48_boxed_i64_and_f64();
}

#[test]
fn struct_enum_tuple_equality_is_structural_and_reference_types_are_identity() {
    value_cases::equality::struct_enum_tuple_equality_is_structural_and_reference_types_are_identity(
    );
}
