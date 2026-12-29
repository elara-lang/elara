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

#[test]
fn hard_memory_ceiling_triggers_emergency_gc_and_returns_err_oom() {
    gc_cases::oom::hard_memory_ceiling_triggers_emergency_gc_and_returns_err_oom();
}

#[test]
fn incremental_gc_reclaims_unreachable_cycles_arrays_tables_structs_enums_and_strings_to_zero_leak()
{
    gc_cases::reclaim::incremental_gc_reclaims_unreachable_cycles_arrays_tables_structs_enums_and_strings_to_zero_leak();
}

#[test]
fn weak_tables_evict_white_keys_and_values_during_atomic_phase() {
    gc_cases::weak::weak_tables_evict_white_keys_and_values_during_atomic_phase();
}

#[test]
fn gc_sweeps_long_and_interned_strings_from_unified_all_objects_and_clears_intern_pool() {
    gc_cases::sweep::gc_sweeps_long_and_interned_strings_from_unified_all_objects_and_clears_intern_pool();
}

#[test]
fn userdata_finalizers_run_once_before_free_during_sweep() {
    gc_cases::sweep::userdata_finalizers_run_once_before_free_during_sweep();
}

#[test]
fn backward_barriers_protect_white_values_written_into_black_arrays_tables_and_structs() {
    gc_cases::barriers::backward_barriers_protect_white_values_written_into_black_arrays_tables_and_structs();
}

#[test]
fn forward_barriers_shade_children_on_upvalue_metatable_and_method_writes() {
    gc_cases::barriers::forward_barriers_shade_children_on_upvalue_metatable_and_method_writes();
}

#[test]
fn gc_step_respects_pause_budget_and_collect_runs_full_cycle() {
    gc_cases::step::gc_step_respects_budget_and_reports_cycle_in_progress();
}
