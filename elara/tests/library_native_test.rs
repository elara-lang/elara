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
