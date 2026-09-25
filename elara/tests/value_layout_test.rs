mod value_cases;

#[test]
fn layouts_match_repr_c_sizes_and_alignments() {
    value_cases::layout::layouts_match_repr_c_sizes_and_alignments();
}
