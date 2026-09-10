mod common;
mod type_cases;

#[test]
fn type_declarations_resolve_hoisted_aliases_and_reject_duplicates_and_by_value_cycles() {
    type_cases::declarations::type_declarations_resolve_hoisted_aliases_and_reject_duplicates_and_by_value_cycles();
}

#[test]
fn static_checker_reports_type_mismatch_with_exact_message() {
    type_cases::checker::static_checker_reports_type_mismatch_with_exact_message();
}

#[test]
fn untyped_code_is_never_checked_and_any_is_compatible_everywhere() {
    type_cases::checker::untyped_code_is_never_checked_and_any_is_compatible_everywhere();
}

#[test]
fn optional_and_tuple_types_accept_nil_and_matching_arities_only() {
    type_cases::info::optional_and_tuple_types_accept_nil_and_matching_arities_only();
}

#[test]
fn runtime_checks_enforce_annotations_on_bindings_calls_fields_and_returns() {
    type_cases::runtime::runtime_checks_enforce_annotations_on_bindings_calls_fields_and_returns();
}
