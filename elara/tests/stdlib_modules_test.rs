mod common;
mod stdlib_cases;

#[test]
fn math_constants_match_defined_values_and_types() {
    stdlib_cases::math_constants::math_constants_match_defined_values_and_types();
}
