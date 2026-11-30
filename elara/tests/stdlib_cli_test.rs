mod stdlib_cli_cases;

#[test]
fn elara_cli_supports_eval_gas_mem_limit_sandbox_lib_disasm_and_version_help() {
    stdlib_cli_cases::options::elara_cli_supports_eval_gas_mem_limit_sandbox_lib_disasm_and_version_help();
}

#[test]
fn cli_diagnostics_and_exit_codes_match_spec_for_compile_runtime_and_usage_errors() {
    stdlib_cli_cases::diagnostics::cli_diagnostics_and_exit_codes_match_spec_for_compile_runtime_and_usage_errors();
}

#[test]
fn elarac_compiles_source_to_elac_and_elara_executes_it_identically() {
    stdlib_cli_cases::script::elarac_compiles_source_to_elac_and_elara_executes_it_identically();
}

#[test]
fn elara_script_execution_reports_root_yield() {
    stdlib_cli_cases::script::elara_script_execution_reports_root_yield();
}

#[test]
fn source_execution_runs_top_level_statements_and_print() {
    stdlib_cli_cases::script::source_execution_runs_top_level_statements_and_print();
}

#[test]
fn repl_evaluates_expressions_prints_values_handles_continuations_and_errors() {
    stdlib_cli_cases::repl::repl_evaluates_expressions_prints_values_handles_continuations_and_errors();
}

#[test]
fn elarac_strip_and_check_flags_produce_stripped_valid_bytecode() {
    stdlib_cli_cases::elarac::elarac_strip_and_check_flags_produce_stripped_valid_bytecode();
}
