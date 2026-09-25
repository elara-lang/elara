mod value_cases;

#[test]
fn nan_tagging_encodes_and_decodes_f64_i48_boxed_i64_bool_nil_and_aligned_objects() {
    value_cases::nan::nan_tagging_encodes_and_decodes_f64_i48_boxed_i64_bool_nil_and_aligned_objects(
    );
}
