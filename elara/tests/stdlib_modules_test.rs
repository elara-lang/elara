mod common;
mod stdlib_cases;

#[test]
fn math_constants_match_defined_values_and_types() {
    stdlib_cases::math_constants::math_constants_match_defined_values_and_types();
}

#[test]
fn math_rounding_and_idiv_follow_floor_trunc_half_away_and_overflow_rules() {
    stdlib_cases::math_rounding::math_rounding_and_idiv_follow_floor_trunc_half_away_and_overflow_rules();
}

#[test]
fn math_transcendental_functions_follow_ieee_domain_results() {
    stdlib_cases::math_transcendental::math_transcendental_functions_follow_ieee_domain_results();
}

#[test]
fn math_min_max_clamp_preserve_selected_type_and_handle_nan() {
    stdlib_cases::math_minmax::math_min_max_clamp_preserve_selected_type_and_handle_nan();
}

#[test]
fn math_random_is_deterministic_after_randomseed_and_respects_bounds() {
    stdlib_cases::math_random::math_random_is_deterministic_after_randomseed_and_respects_bounds();
}
