mod common;
mod stdlib_cases;

#[test]
fn sys_env_and_args_require_sys_env_capability_with_exact_messages() {
    stdlib_cases::sys_env::sys_env_and_args_require_sys_env_capability_with_exact_messages();
}
