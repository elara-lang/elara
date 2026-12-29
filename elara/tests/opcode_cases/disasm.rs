use core::ptr::null_mut;

use elara::compiler::{
    ALL_OPCODES, Instruction, LineRun, OP_ADD, OP_ADDI, OP_CHECKTYPE, OP_CLOSURE, OP_EQ, OP_EQI,
    OP_FORIN, OP_FORLOOP, OP_FORPREP, OP_GETFIELD, OP_GETUPVAL, OP_IMPORT, OP_ISTYPE, OP_JMP,
    OP_LOADI, OP_LOADK, OP_MOVE, OP_NEWENUM, OP_NEWSTRUCT, OP_NOP, OP_SELF, OP_SETFIELD,
    OP_SETUPVAL, OP_TESTSET, OPCODE_COUNT, OPCODE_NAMES, ObjProto, disassemble_instruction,
    disassemble_proto, opcode_name,
};
use elara::value::{GcHeader, ObjType};

fn sample_instruction(opcode: u8) -> Instruction {
    match opcode {
        OP_JMP => Instruction::make_sj(OP_JMP, -7),
        OP_LOADI | OP_FORPREP | OP_FORLOOP | OP_FORIN => Instruction::make_asbx(opcode, 4, -12),
        OP_LOADK | OP_NEWSTRUCT | OP_IMPORT | OP_ISTYPE | OP_CHECKTYPE | OP_CLOSURE => {
            Instruction::make_abx(opcode, 4, 0x0102)
        }
        _ => Instruction::make_abc(opcode, 4, 5, 6),
    }
}

fn empty_proto<'a>(code: &'a [Instruction], line_runs: &'a [LineRun]) -> ObjProto {
    ObjProto {
        header: GcHeader::new(ObjType::Proto, 0),
        code: code.as_ptr() as *mut Instruction,
        ic_slots: null_mut(),
        constants: null_mut(),
        protos: null_mut(),
        upvalues: null_mut(),
        line_runs: line_runs.as_ptr() as *mut LineRun,
        source_name: null_mut(),
        name: null_mut(),
        code_count: code.len() as u32,
        code_capacity: code.len() as u32,
        line_run_count: line_runs.len() as u32,
        line_run_capacity: line_runs.len() as u32,
        const_count: 0,
        const_capacity: 0,
        proto_count: 0,
        proto_capacity: 0,
        num_params: 0,
        is_vararg: 0,
        max_stack_size: 4,
        upvalue_count: 0,
        flags: 0,
    }
}

pub fn disassembler_prints_all_68_opcodes_with_operands() {
    assert_eq!(OPCODE_COUNT, 68);
    assert_eq!(OPCODE_NAMES.len(), OPCODE_COUNT);
    for (index, opcode) in ALL_OPCODES.iter().enumerate() {
        assert_eq!(opcode_name(*opcode), OPCODE_NAMES[index]);
        assert_eq!(*opcode as usize, index);
    }

    let code: Vec<Instruction> = ALL_OPCODES
        .iter()
        .map(|opcode| sample_instruction(*opcode))
        .collect();
    let line_runs = [
        LineRun {
            line: 10,
            count: 20,
        },
        LineRun {
            line: 11,
            count: 48,
        },
    ];
    let proto = empty_proto(&code, &line_runs);
    let output = disassemble_proto(&proto);
    let lines: Vec<&str> = output.lines().collect();
    assert_eq!(lines.len(), 1 + OPCODE_COUNT);
    assert!(lines[0].starts_with("; function <none> source=<none>"));

    for (pc, opcode) in ALL_OPCODES.iter().enumerate() {
        let expected_line = if pc < 20 { 10 } else { 11 };
        let line = lines[pc + 1];
        let prefix = format!("{pc:04} [line {expected_line}] ");
        assert!(
            line.starts_with(&prefix),
            "pc {pc} missing line prefix: {line}"
        );
        let body = &line[prefix.len()..];
        let name = opcode_name(*opcode);
        assert!(
            body.starts_with(name),
            "pc {pc} should start with {name}: {body}"
        );
        let operands = body[name.len()..].trim();
        if *opcode == OP_NOP {
            assert!(operands.is_empty(), "OP_NOP should have no operands");
        } else {
            assert!(!operands.is_empty(), "opcode {name} should print operands");
            assert!(
                operands.contains('[')
                    || operands
                        .chars()
                        .any(|character| character.is_ascii_digit() || character == '-'),
                "opcode {name} operands lack values: {operands}"
            );
        }
    }
    assert!(output.contains("0020 [line 11] OP_SETLIST"));
    assert!(output.contains("0000 [line 10] OP_NOP"));

    assert_eq!(
        disassemble_instruction(Instruction::make_abc(OP_MOVE, 1, 2, 3)),
        "OP_MOVE R[1], R[2]"
    );
    assert_eq!(
        disassemble_instruction(Instruction::make_asbx(OP_LOADI, 3, -42)),
        "OP_LOADI R[3], -42"
    );
    assert_eq!(
        disassemble_instruction(Instruction::make_abx(OP_LOADK, 1, 300)),
        "OP_LOADK R[1], K[300]"
    );
    assert_eq!(
        disassemble_instruction(Instruction::make_sj(OP_JMP, -3)),
        "OP_JMP -3"
    );
    assert_eq!(
        disassemble_instruction(Instruction::make_abc(OP_ADD, 1, 2, 0x80 | 5)),
        "OP_ADD R[1], R[2], K[5]"
    );
    assert_eq!(
        disassemble_instruction(Instruction::make_abc(OP_ADD, 1, 2, 5)),
        "OP_ADD R[1], R[2], R[5]"
    );
    assert_eq!(
        disassemble_instruction(Instruction::make_abc(OP_ADDI, 1, 2, 0xFE)),
        "OP_ADDI R[1], R[2], -2"
    );
    assert_eq!(
        disassemble_instruction(Instruction::make_abc(OP_SETFIELD, 1, 2, 3)),
        "OP_SETFIELD R[1], K[2], R[3]"
    );
    assert_eq!(
        disassemble_instruction(Instruction::make_abc(OP_GETFIELD, 1, 2, 3)),
        "OP_GETFIELD R[1], R[2], K[3]"
    );
    assert_eq!(
        disassemble_instruction(Instruction::make_abc(OP_SELF, 1, 2, 3)),
        "OP_SELF R[1], R[2], K[3]"
    );
    assert_eq!(
        disassemble_instruction(Instruction::make_abc(OP_NEWENUM, 1, 2, 3)),
        "OP_NEWENUM R[1], K[2], 3"
    );
    assert_eq!(
        disassemble_instruction(Instruction::make_abc(OP_EQ, 0, 2, 0x80 | 7)),
        "OP_EQ 0, R[2], K[7]"
    );
    assert_eq!(
        disassemble_instruction(Instruction::make_abc(OP_EQI, 1, 2, 0xFF)),
        "OP_EQI 1, R[2], -1"
    );
    assert_eq!(
        disassemble_instruction(Instruction::make_abc(OP_TESTSET, 1, 2, 0)),
        "OP_TESTSET R[1], R[2], 0"
    );
    assert_eq!(
        disassemble_instruction(Instruction::make_abx(OP_CLOSURE, 1, 2)),
        "OP_CLOSURE R[1], P[2]"
    );
    assert_eq!(
        disassemble_instruction(Instruction::make_abc(OP_GETUPVAL, 1, 2, 0)),
        "OP_GETUPVAL R[1], U[2]"
    );
    assert_eq!(
        disassemble_instruction(Instruction::make_abc(OP_SETUPVAL, 1, 2, 0)),
        "OP_SETUPVAL U[2], R[1]"
    );
    assert!(
        disassemble_instruction(Instruction::make_abc(0xEE, 1, 2, 3))
            .starts_with("OP_UNKNOWN(0xEE)")
    );
}
