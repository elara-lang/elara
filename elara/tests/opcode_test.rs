mod opcode_cases;

#[test]
fn instruction_encoding_decoding_round_trips_all_four_formats_and_boundaries() {
    opcode_cases::formats::instruction_encoding_decoding_round_trips_all_four_formats_and_boundaries();
}

#[test]
fn signed_offsets_sbx_and_sj_round_trip_at_boundaries() {
    opcode_cases::offsets::signed_offsets_sbx_and_sj_round_trip_at_boundaries();
}
