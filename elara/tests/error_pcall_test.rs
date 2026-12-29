mod error_cases;

#[test]
fn pcall_returns_true_result_and_false_error_tuples_without_c_stack_recursion() {
    error_cases::pcall::pcall_returns_true_result_and_false_error_tuples_without_c_stack_recursion(
    );
}

#[test]
fn pcall_on_success_preserves_nil_and_tuple_return_values() {
    error_cases::pcall::pcall_on_success_preserves_nil_and_tuple_return_values();
}
