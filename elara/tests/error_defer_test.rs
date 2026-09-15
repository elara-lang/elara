mod defer_cases;

#[test]
fn defer_blocks_and_bindings_run_in_strict_lifo_order_on_block_exit() {
    defer_cases::registration::defer_blocks_and_bindings_run_in_strict_lifo_order_on_block_exit();
}
