mod common;
mod parser_cases;

#[test]
fn parser_builds_statements_blocks_types_patterns_and_expressions() {
    parser_cases::statements::check_imports_and_exports();
    parser_cases::statements::check_declarations();
    parser_cases::control::check_control_flow();
    parser_cases::control::check_match_and_fn_literals();
    parser_cases::types::check_type_declarations();
    parser_cases::types::check_type_expressions();
    parser_cases::patterns::check_patterns();
    parser_cases::expressions::check_calls_spread_ranges_enums();
    parser_cases::expressions::check_interpolation();
    parser_cases::statements::check_spans_and_errors();
}

#[test]
fn parser_rejects_alternative_patterns_binding_different_names() {
    parser_cases::rejections::check_alternative_patterns();
}

#[test]
fn parser_precedence_matches_binding_power_table_including_right_assoc_power_and_null_coalesce() {
    parser_cases::precedence::check_precedence();
}

#[test]
fn parser_handles_newline_and_semicolon_statement_terminators_and_block_values() {
    parser_cases::disambiguation::check_terminators_and_block_values();
}

#[test]
fn parser_disambiguates_brace_block_map_literal_and_match_arm_blocks() {
    parser_cases::disambiguation::check_brace_disambiguation();
}

#[test]
fn parser_rejects_ranges_outside_for_headers_and_invalid_assignment_positions() {
    parser_cases::rejections::check_ranges_assignments_and_spread();
}
