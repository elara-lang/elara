mod fiber_cases;

#[test]
fn fiber_stack_and_frame_limits_raise_fiber_stack_overflow() {
    fiber_cases::stack::fiber_stack_and_frame_limits_raise_fiber_stack_overflow();
}
