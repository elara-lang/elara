mod opcode_cases;

#[test]
fn fused_branches_consume_trailing_op_jmp() {
    opcode_cases::fused::fused_branches_consume_trailing_op_jmp();
}

#[test]
fn disassembler_prints_all_68_opcodes_with_operands() {
    opcode_cases::disasm::disassembler_prints_all_68_opcodes_with_operands();
}

#[test]
fn instruction_encoding_decoding_round_trips_all_four_formats_and_boundaries() {
    opcode_cases::formats::instruction_encoding_decoding_round_trips_all_four_formats_and_boundaries();
}

#[test]
fn signed_offsets_sbx_and_sj_round_trip_at_boundaries() {
    opcode_cases::offsets::signed_offsets_sbx_and_sj_round_trip_at_boundaries();
}
