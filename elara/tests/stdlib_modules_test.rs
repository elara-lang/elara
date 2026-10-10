mod common;
mod stdlib_cases;

#[test]
fn array_helpers_are_zero_based_handle_negative_indexes_and_update_versions() {
    stdlib_cases::array_structural::array_helpers_are_zero_based_handle_negative_indexes_and_update_versions();
}

#[test]
fn array_method_sugar_matches_module_functions_and_errors() {
    stdlib_cases::array_methods::array_method_sugar_matches_module_functions_and_errors();
}

#[test]
fn array_sort_is_stable_supports_comparators_and_returns_receiver() {
    stdlib_cases::array_query::array_sort_is_stable_supports_comparators_and_returns_receiver();
}

#[test]
fn bit_functions_operate_on_full_64_bits_with_boxed_results() {
    stdlib_cases::bit_ops::bit_functions_operate_on_full_64_bits_with_boxed_results();
}

#[test]
fn bit_shifts_mask_counts_and_distinguish_arithmetic_from_logical_right_shift() {
    stdlib_cases::bit_shifts::bit_shifts_mask_counts_and_distinguish_arithmetic_from_logical_right_shift();
}

#[test]
fn bit_rotations_counts_and_swap_bytes_match_defined_semantics() {
    stdlib_cases::bit_rotations::bit_rotations_counts_and_swap_bytes_match_defined_semantics();
}

#[test]
fn bit_functions_reject_float_and_report_exact_errors() {
    stdlib_cases::bit_errors::bit_functions_reject_float_and_report_exact_errors();
}

#[test]
fn fiber_module_functions_match_yield_keyword_and_status_strings() {
    stdlib_cases::fiber_module::fiber_module_functions_match_yield_keyword_and_status_strings();
}

#[test]
fn math_constants_match_defined_values_and_types() {
    stdlib_cases::math_constants::math_constants_match_defined_values_and_types();
}

#[test]
fn math_rounding_and_idiv_follow_floor_trunc_half_away_and_overflow_rules() {
    stdlib_cases::math_rounding::math_rounding_and_idiv_follow_floor_trunc_half_away_and_overflow_rules();
}

#[test]
fn math_transcendental_functions_follow_ieee_domain_results() {
    stdlib_cases::math_transcendental::math_transcendental_functions_follow_ieee_domain_results();
}

#[test]
fn math_min_max_clamp_preserve_selected_type_and_handle_nan() {
    stdlib_cases::math_minmax::math_min_max_clamp_preserve_selected_type_and_handle_nan();
}

#[test]
fn math_random_is_deterministic_after_randomseed_and_respects_bounds() {
    stdlib_cases::math_random::math_random_is_deterministic_after_randomseed_and_respects_bounds();
}

#[test]
fn string_indexing_and_length_are_zero_based_byte_based_and_immutable() {
    stdlib_cases::string_indexing::string_indexing_and_length_are_zero_based_byte_based_and_immutable();
}

#[test]
fn string_slice_find_byte_char_handle_negative_indexes_and_bounds() {
    stdlib_cases::string_byte_char::string_slice_find_byte_char_handle_negative_indexes_and_bounds(
    );
}

#[test]
fn string_replace_split_rep_trim_case_and_prefix_suffix_follow_defined_edges() {
    stdlib_cases::string_split_rep::string_replace_split_rep_trim_case_and_prefix_suffix_follow_defined_edges();
}

#[test]
fn string_utf8_helpers_validate_and_count_scalar_values() {
    stdlib_cases::string_utf8::string_utf8_helpers_validate_and_count_scalar_values();
}

#[test]
fn string_functions_report_exact_type_and_arity_errors() {
    stdlib_cases::string_errors::string_functions_report_exact_type_and_arity_errors();
}

#[test]
fn sys_telemetry_reports_clock_memory_gas_and_version() {
    stdlib_cases::sys_telemetry::sys_telemetry_reports_clock_memory_gas_and_version();
}

#[test]
fn sys_env_returns_nil_for_missing_or_non_utf8_variables() {
    stdlib_cases::sys_env::sys_env_returns_nil_for_missing_or_non_utf8_variables();
}

#[test]
fn sys_args_is_frozen_and_reflects_host_or_cli_arguments() {
    stdlib_cases::sys_args::sys_args_is_frozen_and_reflects_host_or_cli_arguments();
}

#[test]
fn table_helpers_preserve_iteration_order_and_respect_frozen_and_valid_keys() {
    stdlib_cases::table_helpers::table_helpers_preserve_iteration_order_and_respect_frozen_and_valid_keys();
}

#[test]
fn table_clone_copies_entries_and_metatable_but_not_frozen_flag() {
    stdlib_cases::table_clone::table_clone_copies_entries_and_metatable_but_not_frozen_flag();
}
