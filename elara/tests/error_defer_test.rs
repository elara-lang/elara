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
