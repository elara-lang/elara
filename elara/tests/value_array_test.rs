mod value_cases;

#[test]
fn array_indexing_normalizes_negative_reads_appends_at_len_and_rejects_out_of_bounds() {
    value_cases::array::array_indexing_normalizes_negative_reads_appends_at_len_and_rejects_out_of_bounds();
}
