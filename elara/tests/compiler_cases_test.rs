mod common;
mod compiler_cases;

#[test]
fn compiler_reports_register_local_upvalue_constant_and_type_errors() {
    compiler_cases::limits::compiler_reports_register_local_upvalue_constant_and_type_errors();
}

#[test]
fn compiler_encodes_module_prologue_imports_exports_and_epilogue() {
    compiler_cases::module_codegen::compiler_encodes_module_prologue_imports_exports_and_epilogue();
}

#[test]
fn compiler_emits_struct_enum_tuple_array_table_and_method_sequences() {
    compiler_cases::aggregates::compiler_emits_struct_enum_tuple_array_table_and_method_sequences();
}

#[test]
fn compiler_compiles_patterns_match_loops_and_defer_closing_on_all_exits() {
    compiler_cases::control_flow::compiler_compiles_patterns_match_loops_and_defer_closing_on_all_exits();
}

#[test]
fn compiler_folds_constants_and_selects_immediates_rk_and_fused_branches() {
    compiler_cases::proto::compiler_folds_constants_and_selects_immediates_rk_and_fused_branches();
}

#[test]
fn compiler_resolves_scopes_upvalues_hoisting_and_inlines_consts() {
    compiler_cases::frontend::compiler_resolves_scopes_upvalues_hoisting_and_inlines_consts();
}

#[test]
fn let_is_immutable_var_is_mutable_and_const_is_inlined_without_a_register() {
    compiler_cases::bindings::let_is_immutable_var_is_mutable_and_const_is_inlined_without_a_register();
}

#[test]
fn duplicate_bindings_self_init_undeclared_names_and_const_assignment_are_rejected() {
    compiler_cases::bindings::duplicate_bindings_self_init_undeclared_names_and_const_assignment_are_rejected();
}

#[test]
fn compound_assignment_evaluates_place_expressions_exactly_once() {
    compiler_cases::places::compound_assignment_evaluates_place_expressions_exactly_once();
}

#[test]
fn scopes_shadowing_and_place_checks_are_enforced() {
    compiler_cases::places::scopes_shadowing_and_place_checks_are_enforced();
}

#[test]
fn if_expressions_lower_truthiness_branch_values_else_if_chains_and_nil() {
    compiler_cases::if_expr::if_expressions_lower_truthiness_branch_values_else_if_chains_and_nil();
}

#[test]
fn break_continue_return_and_defer_interact_in_lifo_order() {
    compiler_cases::loops::break_continue_return_and_defer_interact_in_lifo_order();
}

#[test]
fn for_ranges_handle_positive_negative_float_steps_and_per_iteration_closure_capture() {
    compiler_cases::range_for::for_ranges_handle_positive_negative_float_steps_and_per_iteration_closure_capture();
}

#[test]
fn for_iterables_cover_array_table_and_string_and_detect_structural_mutation() {
    compiler_cases::iterable_for::for_iterables_compile_and_lower_loops();
    compiler_cases::iterable_for_runtime::iterable_iterators_cover_arrays_tables_strings_and_mutation_errors();
}

#[test]
fn destructuring_binds_tuples_arrays_and_structs_and_reports_pattern_failures() {
    compiler_cases::destructuring::destructuring_binds_tuples_arrays_and_structs_and_reports_pattern_failures();
}

#[test]
fn let_var_for_patterns_report_pattern_match_failed_and_annotated_let_reports_type_mismatch() {
    compiler_cases::binding_patterns::let_var_for_patterns_report_pattern_match_failed_and_annotated_let_reports_type_mismatch();
}

#[test]
fn match_supports_literals_wildcards_bindings_guards_and_returns_arm_values() {
    compiler_cases::match_expr::match_supports_literals_wildcards_bindings_guards_and_returns_arm_values();
}

#[test]
fn failed_patterns_have_no_side_effects_and_non_exhaustive_match_errors() {
    compiler_cases::match_failures::failed_patterns_have_no_side_effects_and_non_exhaustive_match_errors();
}

#[test]
fn tuple_array_struct_and_enum_patterns_bind_fields_payloads_and_rest_slices() {
    compiler_cases::patterns::tuple_array_struct_and_enum_patterns_bind_fields_payloads_and_rest_slices();
}

#[test]
fn alternative_patterns_require_identical_bindings_and_try_left_to_right() {
    compiler_cases::alternatives::alternative_patterns_require_identical_bindings_and_try_left_to_right();
}
