mod error_cases;

#[test]
fn pcall_catches_runtime_panic_and_module_and_verify_errors() {
    error_cases::unwind::pcall_catches_runtime_panic_and_module_and_verify_errors();
}

#[test]
fn gas_and_oom_bypass_pcall_skip_defer_hooks_and_unwind_to_host() {
    error_cases::unwind::gas_and_oom_bypass_pcall_skip_defer_hooks_and_unwind_to_host();
}
