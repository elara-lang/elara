mod vm_cases;

#[test]
fn vm_executes_calls_returns_tuples_spread_variadics_methods_and_metamethods() {
    vm_cases::execute::vm_executes_calls_returns_tuples_spread_variadics_methods_and_metamethods();
}

#[test]
fn vm_fused_branches_and_inline_caches_produce_correct_results_on_mutation() {
    vm_cases::fused_ic::vm_fused_branches_and_inline_caches_produce_correct_results_on_mutation();
}

#[test]
fn array_call_forms_handle_spread_and_open_top_conventions() {
    vm_cases::calls::array_call_forms_handle_spread_and_open_top_conventions();
}

#[test]
fn istype_checktype_gettag_and_struct_enum_constructors_execute() {
    vm_cases::types_loops::istype_checktype_gettag_and_struct_enum_constructors_execute();
}

#[test]
fn vm_stack_growth_rebases_frames_and_open_upvalues() {
    vm_cases::frames::vm_stack_growth_rebases_frames_and_open_upvalues();
}

#[test]
fn vm_tail_calls_reuse_frames_and_pcall_wraps_true_and_false_tuples() {
    vm_cases::tailcall::vm_tail_calls_reuse_frames_and_pcall_wraps_true_and_false_tuples();
}

#[test]
fn vm_struct_enum_field_method_and_type_checking_errors_match_spec() {
    vm_cases::operators::vm_struct_enum_field_method_and_type_checking_errors_match_spec();
}

#[test]
fn vm_gas_accounting_halts_on_backward_jumps_loops_and_calls() {
    vm_cases::gas::vm_gas_accounting_halts_on_backward_jumps_loops_and_calls();
}

#[test]
fn gas_exhaustion_bypasses_pcall_and_skips_defer_hooks() {
    vm_cases::gas::gas_exhaustion_bypasses_pcall_and_skips_defer_hooks();
}
