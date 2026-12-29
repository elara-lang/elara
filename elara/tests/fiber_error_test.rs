mod fiber_cases;

#[test]
fn fiber_resume_returns_true_on_yield_or_return_and_false_on_caught_error() {
    fiber_cases::errors::fiber_resume_returns_true_on_yield_or_return_and_false_on_caught_error();
}

#[test]
fn non_catchable_limits_unwind_fibers_to_host_and_dead_fibers_cannot_resume() {
    fiber_cases::errors::non_catchable_limits_unwind_fibers_to_host_and_dead_fibers_cannot_resume();
}

#[test]
fn yielding_across_c_boundary_raises_exact_error() {
    fiber_cases::errors::yielding_across_c_boundary_raises_exact_error();
}
