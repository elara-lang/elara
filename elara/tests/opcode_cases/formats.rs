use core::mem::{align_of, size_of};

use elara::compiler::{ALL_OPCODES, Instruction, OP_JMP, OP_NOP, OPCODE_COUNT};

pub fn instruction_encoding_decoding_round_trips_all_four_formats_and_boundaries() {
    assert_eq!(size_of::<Instruction>(), 4);
    assert_eq!(align_of::<Instruction>(), 4);
    assert_eq!(OPCODE_COUNT, 68);
    assert_eq!(ALL_OPCODES.len(), OPCODE_COUNT);
    for (index, opcode) in ALL_OPCODES.iter().enumerate() {
        assert_eq!(*opcode as usize, index, "opcode table must be complete");
    }

    let abc = Instruction::make_abc(0x12, 0x34, 0x56, 0x78);
    assert_eq!(abc.opcode_raw(), 0x12);
    assert_eq!(abc.a(), 0x34);
    assert_eq!(abc.b(), 0x56);
    assert_eq!(abc.c(), 0x78);
    assert_eq!(abc.0, 0x5678_3412);
    let boundaries = Instruction::make_abc(0xFF, 0xFF, 0xFF, 0xFF);
    assert_eq!(
        (
            boundaries.opcode_raw(),
            boundaries.a(),
            boundaries.b(),
            boundaries.c()
        ),
        (0xFF, 0xFF, 0xFF, 0xFF)
    );
    let zero = Instruction::make_abc(OP_NOP, 0, 0, 0);
    assert_eq!(zero.0, 0);

    let abx = Instruction::make_abx(0x03, 0xAB, 0xFFFE);
    assert_eq!(abx.opcode_raw(), 0x03);
    assert_eq!(abx.a(), 0xAB);
    assert_eq!(abx.bx(), 0xFFFE);
    assert_eq!(abx.b(), 0xFF);
    assert_eq!(abx.c(), 0xFE);
    assert_eq!(Instruction::make_abx(0xFF, 0xFF, 0).bx(), 0);
    assert_eq!(Instruction::make_abx(0xFF, 0xFF, 0xFFFF).bx(), 0xFFFF);

    let asbx = Instruction::make_asbx(0x02, 0xCD, -12345);
    assert_eq!(asbx.opcode_raw(), 0x02);
    assert_eq!(asbx.a(), 0xCD);
    assert_eq!(asbx.sbx(), -12345);
    assert_eq!(Instruction::make_asbx(0xFF, 0xFF, -32767).sbx(), -32767);
    assert_eq!(Instruction::make_asbx(0xFF, 0xFF, 32768).sbx(), 32768);

    let sj = Instruction::make_sj(OP_JMP, -123456);
    assert_eq!(sj.opcode_raw(), OP_JMP);
    assert_eq!(sj.sj(), -123456);
    assert_eq!(Instruction::make_sj(OP_JMP, -8_388_607).sj(), -8_388_607);
    assert_eq!(Instruction::make_sj(OP_JMP, 8_388_608).sj(), 8_388_608);

    for opcode in ALL_OPCODES {
        let abc = Instruction::make_abc(opcode, 1, 2, 3);
        assert_eq!(
            (abc.opcode_raw(), abc.a(), abc.b(), abc.c()),
            (opcode, 1, 2, 3)
        );
        let abx = Instruction::make_abx(opcode, 4, 0x1234);
        assert_eq!((abx.opcode_raw(), abx.a(), abx.bx()), (opcode, 4, 0x1234));
        let asbx = Instruction::make_asbx(opcode, 5, -32767);
        assert_eq!(
            (asbx.opcode_raw(), asbx.a(), asbx.sbx()),
            (opcode, 5, -32767)
        );
        let sj = Instruction::make_sj(opcode, 42);
        assert_eq!((sj.opcode_raw(), sj.sj()), (opcode, 42));
    }

    let mut patched = Instruction::make_abc(0x20, 1, 2, 3);
    patched.patch_a(200);
    assert_eq!(
        (patched.opcode_raw(), patched.a(), patched.b(), patched.c()),
        (0x20, 200, 2, 3)
    );
    patched.patch_b_c(201, 202);
    assert_eq!(
        (patched.opcode_raw(), patched.a(), patched.b(), patched.c()),
        (0x20, 200, 201, 202)
    );
    patched.patch_c(203);
    assert_eq!(
        (patched.opcode_raw(), patched.a(), patched.b(), patched.c()),
        (0x20, 200, 201, 203)
    );

    let mut jump = Instruction::make_sj(OP_JMP, 7);
    jump.patch_sj(-99);
    assert_eq!(jump.opcode_raw(), OP_JMP);
    assert_eq!(jump.sj(), -99);
}
