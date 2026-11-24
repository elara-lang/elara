mod stdlib_cli_cases;

#[test]
fn elara_cli_supports_eval_gas_mem_limit_sandbox_lib_disasm_and_version_help() {
    stdlib_cli_cases::options::elara_cli_supports_eval_gas_mem_limit_sandbox_lib_disasm_and_version_help();
}

#[test]
fn cli_diagnostics_and_exit_codes_match_spec_for_compile_runtime_and_usage_errors() {
    stdlib_cli_cases::diagnostics::cli_diagnostics_and_exit_codes_match_spec_for_compile_runtime_and_usage_errors();
}
