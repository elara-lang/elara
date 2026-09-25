mod common;
mod stdlib_cases;

#[test]
fn prelude_bindings_are_auto_available_shadowable_and_print_respects_capability() {
    stdlib_cases::prelude::prelude_bindings_are_auto_available_shadowable_and_print_respects_capability();
}

#[test]
fn tostring_formats_all_types_and_uses_tostring_metamethods() {
    stdlib_cases::tostring::tostring_formats_all_types_and_uses_tostring_metamethods();
}

#[test]
fn type_returns_canonical_names_for_all_runtime_types() {
    stdlib_cases::type_name::type_returns_canonical_names_for_all_runtime_types();
}
