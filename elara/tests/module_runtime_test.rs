mod common;
mod module_cases;

#[test]
fn importing_same_module_twice_returns_the_same_frozen_singleton() {
    module_cases::runtime::importing_same_module_twice_returns_the_same_frozen_singleton();
}

#[test]
fn circular_import_cycle_fails_with_exact_err_module_message() {
    module_cases::runtime::circular_import_cycle_fails_with_exact_err_module_message();
}

#[test]
fn intrinsic_modules_win_over_files_and_capability_errors_are_exact() {
    module_cases::runtime::intrinsic_modules_win_over_files_and_capability_errors_are_exact();
}
