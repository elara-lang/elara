mod error_cases;

#[test]
fn stack_trace_captures_lines_functions_native_frames_and_omitted_tail_calls() {
    error_cases::stack::stack_trace_captures_lines_functions_native_frames_and_omitted_tail_calls();
}
