mod defer_cases;

#[test]
fn defer_blocks_and_bindings_run_in_strict_lifo_order_on_block_exit() {
    defer_cases::registration::defer_blocks_and_bindings_run_in_strict_lifo_order_on_block_exit();
}

#[test]
fn defer_without_close_metamethod_raises_exact_error_and_nil_false_are_ignored() {
    defer_cases::close::defer_without_close_metamethod_raises_exact_error_and_nil_false_are_ignored(
    );
}

#[test]
fn defer_runs_on_return_break_continue_and_error_unwinding_with_err_argument() {
    defer_cases::exit_paths::defer_runs_on_return_break_continue_and_error_unwinding_with_err_argument();
}

#[test]
fn errors_in_close_hooks_replace_the_inflight_error_while_remaining_hooks_run() {
    defer_cases::hook_errors::errors_in_close_hooks_replace_the_inflight_error_while_remaining_hooks_run();
}

#[test]
fn defer_inside_loop_body_runs_per_iteration_and_disables_tail_calls_for_the_function() {
    defer_cases::loop_close::defer_inside_loop_body_runs_per_iteration_and_disables_tail_calls_for_the_function();
}
