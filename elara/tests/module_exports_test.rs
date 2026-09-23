mod common;
mod module_cases;

#[test]
fn module_exports_values_and_types_while_private_locals_stay_isolated() {
    module_cases::scope::module_exports_values_and_types_while_private_locals_stay_isolated();
}
