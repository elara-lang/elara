mod gc_cases;

#[test]
fn gc_collect_reclaims_unreachable_objects_and_bytes_used_reflects_heap() {
    gc_cases::collect::gc_collect_reclaims_unreachable_objects_and_bytes_used_reflects_heap();
}

#[test]
fn gc_step_respects_budget_and_reports_cycle_in_progress() {
    gc_cases::step::gc_step_respects_budget_and_reports_cycle_in_progress();
}

#[test]
fn gc_set_pause_budget_validates_positive_values() {
    gc_cases::budget::gc_set_pause_budget_validates_positive_values();
}

#[test]
fn gc_marks_open_and_closed_upvalues_and_their_values() {
    gc_cases::mark::gc_marks_open_and_closed_upvalues_and_their_values();
}
