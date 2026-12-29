use elara::compiler::{ELARA_SBX_BIAS, ELARA_SJ_BIAS, Instruction, NO_JUMP, OP_JMP};

pub fn signed_offsets_sbx_and_sj_round_trip_at_boundaries() {
    assert_eq!(ELARA_SBX_BIAS, 32767);
    assert_eq!(ELARA_SJ_BIAS, 8_388_607);
    assert_eq!(NO_JUMP, u32::MAX);

    assert_eq!(Instruction::make_asbx(1, 0, -32767).sbx(), -32767);
    assert_eq!(Instruction::make_asbx(1, 0, 32768).sbx(), 32768);
    for offset in [
        -32767i32, -32766, -16384, -2, -1, 0, 1, 2, 16384, 32766, 32767, 32768,
    ] {
        let instruction = Instruction::make_asbx(0x2F, 7, offset);
        assert_eq!(instruction.sbx(), offset, "sBx offset {offset}");
        assert_eq!(instruction.a(), 7);
        let biased = (instruction.0 >> 16) & 0xFFFF;
        assert_eq!(biased as i32, offset + ELARA_SBX_BIAS);
    }
    assert_eq!(Instruction::make_asbx(0x2F, 7, -32767).0 >> 16, 0);
    assert_eq!(Instruction::make_asbx(0x2F, 7, 32768).0 >> 16, 0xFFFF);

    assert_eq!(Instruction::make_sj(OP_JMP, -8_388_607).sj(), -8_388_607);
    assert_eq!(Instruction::make_sj(OP_JMP, 8_388_608).sj(), 8_388_608);
    for offset in [
        -8_388_607i32,
        -8_388_606,
        -4_194_304,
        -2,
        -1,
        0,
        1,
        2,
        4_194_304,
        8_388_606,
        8_388_607,
        8_388_608,
    ] {
        let instruction = Instruction::make_sj(OP_JMP, offset);
        assert_eq!(instruction.sj(), offset, "sJ offset {offset}");
        let biased = (instruction.0 >> 8) & 0xFF_FFFF;
        assert_eq!(biased as i32, offset + ELARA_SJ_BIAS);
    }
    assert_eq!(Instruction::make_sj(OP_JMP, -8_388_607).0 >> 8, 0);
    assert_eq!(Instruction::make_sj(OP_JMP, 8_388_608).0 >> 8, 0xFF_FFFF);

    let mut jump = Instruction::make_sj(OP_JMP, 0);
    for offset in [-8_388_607i32, -1, 0, 1, 8_388_608] {
        jump.patch_sj(offset);
        assert_eq!(jump.opcode_raw(), OP_JMP);
        assert_eq!(jump.sj(), offset);
    }
}
