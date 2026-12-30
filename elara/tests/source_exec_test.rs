mod common;
mod source_exec_cases;

#[test]
fn cli_eval_and_file_print_arithmetic_and_interpolation() {
    source_exec_cases::passing::cli_eval_and_file_print_arithmetic_and_interpolation();
}

#[test]
fn cli_source_and_aot_print_the_same_output() {
    source_exec_cases::passing::cli_source_and_aot_print_the_same_output();
}

#[test]
fn currently_working_language_subset_runs_from_source() {
    source_exec_cases::passing::currently_working_language_subset_runs_from_source();
}

#[test]
fn cli_reports_compile_and_type_errors_with_nonzero_exit() {
    source_exec_cases::passing::cli_reports_compile_and_type_errors_with_nonzero_exit();
}

#[test]
fn elara_eval_runs_source_and_aot_and_reports_errors() {
    source_exec_cases::passing::elara_eval_runs_source_and_aot_and_reports_errors();
}

#[test]
fn pending_p0_source_programs_currently_miss_spec_behavior() {
    source_exec_cases::pending::pending_p0_source_programs_currently_miss_spec_behavior();
}

#[test]
#[ignore = "issue #2: production codegen for structs, enums, and ranges"]
fn structs_enums_and_ranges_match_nominal_runtime_behavior() {
    source_exec_cases::pending::structs_enums_and_ranges_match_nominal_runtime_behavior();
}

#[test]
#[ignore = "issue #3: defer hooks on return, break, error, and tail calls"]
fn defer_runs_on_return() {
    source_exec_cases::pending::defer_runs_on_return();
}

#[test]
#[ignore = "issue #4: captured writes and nested closures"]
fn captured_writes_update_shared_upvalues() {
    source_exec_cases::pending::captured_writes_update_shared_upvalues();
}

#[test]
#[ignore = "issue #5: match alternatives, rest, typed patterns, and exhaustiveness"]
fn match_or_patterns_try_each_alternative() {
    source_exec_cases::pending::match_or_patterns_try_each_alternative();
}

#[test]
#[ignore = "issue #6: call spread and shadowed pcall"]
fn call_spread_expands_array_arguments() {
    source_exec_cases::pending::call_spread_expands_array_arguments();
}

#[test]
#[ignore = "issue #7: prelude stdlib modules and fiber.yield"]
fn prelude_math_abs_is_callable_from_source() {
    source_exec_cases::pending::prelude_math_abs_is_callable_from_source();
}

#[test]
#[ignore = "issue #8: yield across nested calls and upvalues"]
fn nested_yield_resumes_with_the_resume_value() {
    source_exec_cases::pending::nested_yield_resumes_with_the_resume_value();
}

#[test]
#[ignore = "issue #9: gradual type annotations at runtime"]
fn gradual_int_annotation_rejects_string_at_runtime() {
    source_exec_cases::pending::gradual_int_annotation_rejects_string_at_runtime();
}
