mod fiber_cases;

#[test]
fn fibers_pass_values_in_and_out_through_create_resume_and_yield() {
    fiber_cases::runtime::fibers_pass_values_in_and_out_through_create_resume_and_yield();
}

#[test]
fn nested_fiber_chains_switch_statuses_suspended_running_normal_dead() {
    fiber_cases::runtime::nested_fiber_chains_switch_statuses_suspended_running_normal_dead();
}
