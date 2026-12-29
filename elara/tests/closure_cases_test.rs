mod closure_cases;
mod common;

#[test]
fn functions_enforce_strict_arity_and_parameter_type_checks() {
    closure_cases::functions::functions_compile_and_call_dispatch();
    closure_cases::arity::strict_arity_and_parameter_return_checks();
}

#[test]
fn closures_share_mutable_captures_before_and_after_block_exit() {
    closure_cases::captures::closures_share_mutable_captures_before_and_after_block_exit();
}

#[test]
fn for_loop_and_block_lets_capture_distinct_cells_per_iteration() {
    closure_cases::captures::for_loop_and_block_lets_capture_distinct_cells_per_iteration();
}

#[test]
fn methods_bind_self_resolve_on_struct_enum_and_table_and_report_missing_methods() {
    closure_cases::methods::methods_bind_self_resolve_on_struct_enum_and_table_and_report_missing_methods();
}

#[test]
fn variadic_rest_collects_extra_args_and_spread_expands_arrays_in_calls_and_literals() {
    closure_cases::variadics::variadic_rest_collects_extra_args_and_spread_expands_arrays_in_calls_and_literals();
}

#[test]
fn tuples_group_and_destructure_with_correct_arities() {
    closure_cases::tuples::tuples_group_and_destructure_with_correct_arities();
}

#[test]
fn tail_calls_reuse_frames_and_are_disabled_when_a_defer_exists_in_the_function() {
    closure_cases::tailcall::tail_calls_reuse_frames_and_are_disabled_when_a_defer_exists_in_the_function();
}

#[test]
fn two_closures_capturing_same_local_share_mutations_before_and_after_return() {
    closure_cases::upvalues::two_closures_capturing_same_local_share_mutations_before_and_after_return();
}

#[test]
fn close_upvalues_from_migrates_open_cells_to_heap_and_is_idempotent() {
    closure_cases::upvalues::close_upvalues_from_migrates_open_cells_to_heap_and_is_idempotent();
}

#[test]
fn nested_three_level_closures_capture_and_mutate_across_stack_realloc() {
    closure_cases::upvalues::nested_three_level_closures_capture_and_mutate_across_stack_realloc();
}
