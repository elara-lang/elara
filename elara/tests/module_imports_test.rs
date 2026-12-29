mod common;
mod module_cases;

#[test]
fn named_imports_bind_values_and_exported_types_and_reject_missing_exports() {
    module_cases::named_imports::named_imports_bind_values_and_exported_types_and_reject_missing_exports();
}

#[test]
fn namespace_imports_infer_aliases_and_reject_invalid_or_duplicate_names() {
    module_cases::namespace_imports::namespace_imports_infer_aliases_and_reject_invalid_or_duplicate_names();
}
