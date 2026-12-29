mod vm_cases;

#[test]
fn vm_executes_calls_returns_tuples_spread_variadics_methods_and_metamethods() {
    vm_cases::execute::vm_executes_calls_returns_tuples_spread_variadics_methods_and_metamethods();
}

#[test]
fn vm_fused_branches_and_inline_caches_produce_correct_results_on_mutation() {
    vm_cases::fused_ic::vm_fused_branches_and_inline_caches_produce_correct_results_on_mutation();
}
