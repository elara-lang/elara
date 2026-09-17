mod error_cases;

#[test]
fn panic_preserves_arbitrary_error_values_and_assert_defaults_to_exact_message() {
    error_cases::intrinsics::panic_preserves_arbitrary_error_values_and_assert_defaults_to_exact_message();
}
