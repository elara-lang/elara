mod library_native_cases;

#[test]
fn host_byte_loader_resolves_source_and_bytecode_with_normalized_keys_and_fallthrough() {
    library_native_cases::loader::host_byte_loader_resolves_source_and_bytecode_with_normalized_keys_and_fallthrough();
}

#[test]
fn host_loader_module_error_stops_resolution_and_other_statuses_abort() {
    library_native_cases::loader::host_loader_module_error_stops_resolution_and_other_statuses_abort();
}

#[test]
fn native_registry_replaces_openers_loads_without_native_capability_and_validates_tables() {
    library_native_cases::native::native_registry_replaces_openers_loads_without_native_capability_and_validates_tables();
}

#[test]
fn native_so_loads_with_capability_is_hidden_without_and_dlcloses_failed_opens() {
    library_native_cases::native_so::native_so_loads_with_capability_is_hidden_without_and_dlcloses_failed_opens();
}

#[test]
fn native_so_handle_stays_open_until_after_gc_heap_free_on_close() {
    library_native_cases::native_so::native_so_handle_stays_open_until_after_gc_heap_free_on_close(
    );
}

#[test]
fn native_callbacks_are_reentrant_and_yield_across_boundary_is_rejected() {
    library_native_cases::reentrant::native_callbacks_are_reentrant_and_yield_across_boundary_is_rejected();
}

#[test]
fn intrinsic_names_shadow_files_native_registry_and_byte_loader() {
    library_native_cases::intrinsic::intrinsic_names_shadow_files_native_registry_and_byte_loader();
}
