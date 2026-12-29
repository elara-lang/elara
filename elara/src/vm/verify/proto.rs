use crate::compiler::bytecode::{BytecodeConstant, BytecodeProto, BytecodeType, BytecodeTypeTable};
use crate::compiler::{self as c, Instruction};

use super::VerifyError;

const FUSED_OPCODES: [u8; 9] = [
    c::OP_EQ,
    c::OP_LT,
    c::OP_LE,
    c::OP_EQI,
    c::OP_LTI,
    c::OP_LEI,
    c::OP_TEST,
    c::OP_TESTSET,
    c::OP_COALESCE,
];

pub(super) fn verify_proto_tree(
    root: &BytecodeProto,
    types: &BytecodeTypeTable,
    strip_debug: bool,
) -> Result<(), VerifyError> {
    if !root.upvalues.is_empty() {
        return Err(VerifyError::new(
            "Root module prototype must have no upvalues",
        ));
    }
    verify_proto(root, types, strip_debug, None)
}

fn verify_proto(
    proto: &BytecodeProto,
    types: &BytecodeTypeTable,
    strip_debug: bool,
    parent: Option<&BytecodeProto>,
) -> Result<(), VerifyError> {
    if proto.max_stack_size == 0 {
        return Err(VerifyError::new(
            "Prototype max_stack_size must be at least 1",
        ));
    }
    if proto.num_params > proto.max_stack_size {
        return Err(VerifyError::new(
            "Prototype num_params exceeds max_stack_size",
        ));
    }
    if proto.is_vararg > 1 {
        return Err(VerifyError::new("Invalid prototype is_vararg value"));
    }
    if proto.flags & !(c::PROTO_FLAG_MODULE | c::PROTO_FLAG_METHOD) != 0 {
        return Err(VerifyError::new("Unknown prototype flags"));
    }
    if proto.upvalues.len() > usize::from(u8::MAX) {
        return Err(VerifyError::new("Too many upvalues (max 255)"));
    }
    if proto.code.is_empty() {
        return Err(VerifyError::new("Prototype code must not be empty"));
    }
    if proto.constants.len() > usize::from(u16::MAX) {
        return Err(VerifyError::new("Too many constants (max 65535)"));
    }
    if proto.children.len() > usize::from(u16::MAX) {
        return Err(VerifyError::new("Too many child prototypes"));
    }
    if let Some(parent) = parent {
        for (index, upvalue) in proto.upvalues.iter().enumerate() {
            if upvalue.is_local > 1 {
                return Err(VerifyError::new(format!(
                    "Invalid upvalue descriptor at index {index}"
                )));
            }
            if upvalue.is_const > 1 || upvalue.reserved != 0 {
                return Err(VerifyError::new(format!(
                    "Invalid upvalue descriptor at index {index}"
                )));
            }
            if upvalue.is_local == 1 {
                if upvalue.index >= parent.max_stack_size {
                    return Err(VerifyError::new(format!(
                        "Child upvalue {index} local index out of bounds"
                    )));
                }
            } else if usize::from(upvalue.index) >= parent.upvalues.len() {
                return Err(VerifyError::new(format!(
                    "Child upvalue {index} parent upvalue index out of bounds"
                )));
            }
        }
    }

    for constant in &proto.constants {
        if let BytecodeConstant::Type(index) = constant
            && *index as usize >= types.types.len()
        {
            return Err(VerifyError::new(format!(
                "Type constant index {index} out of bounds"
            )));
        }
    }

    if strip_debug {
        if !proto.source_name.is_empty() || !proto.name.is_empty() || !proto.line_runs.is_empty() {
            return Err(VerifyError::new(
                "Stripped bytecode contains debug information",
            ));
        }
    } else {
        let mut total = 0u64;
        for run in &proto.line_runs {
            if run.line == 0 {
                return Err(VerifyError::new("Line table contains line 0"));
            }
            if run.count == 0 {
                return Err(VerifyError::new("Line table contains zero count"));
            }
            total = total.saturating_add(u64::from(run.count));
        }
        if total != proto.code.len() as u64 {
            return Err(VerifyError::new(
                "Line table does not cover the code stream",
            ));
        }
    }

    let max_stack = usize::from(proto.max_stack_size);
    let code_count = proto.code.len();
    for (pc, word) in proto.code.iter().enumerate() {
        let instruction = Instruction(*word);
        let opcode = instruction.opcode_raw();
        if usize::from(opcode) >= c::OPCODE_COUNT {
            return Err(VerifyError::new(format!(
                "Invalid opcode 0x{opcode:02X} at pc {pc}"
            )));
        }
        let a = instruction.a();
        let b = instruction.b();
        let c = instruction.c();
        let check_reg = |register: u8| -> Result<(), VerifyError> {
            if usize::from(register) >= max_stack {
                Err(VerifyError::new(format!(
                    "Register R[{register}] out of bounds at pc {pc}"
                )))
            } else {
                Ok(())
            }
        };
        let check_range = |start: u8, count: u8| -> Result<(), VerifyError> {
            if count == 0 {
                return Ok(());
            }
            let end = usize::from(start) + usize::from(count) - 1;
            if end >= max_stack {
                Err(VerifyError::new(format!(
                    "Register range at pc {pc} is out of bounds"
                )))
            } else {
                Ok(())
            }
        };
        let check_constant = |index: usize| -> Result<&BytecodeConstant, VerifyError> {
            proto.constants.get(index).ok_or_else(|| {
                VerifyError::new(format!("Constant index {index} out of bounds at pc {pc}"))
            })
        };
        let check_string_constant = |index: usize| -> Result<(), VerifyError> {
            match check_constant(index)? {
                BytecodeConstant::String(_) => Ok(()),
                _ => Err(VerifyError::new(format!(
                    "Constant {index} must be a string at pc {pc}"
                ))),
            }
        };
        let check_type_constant = |index: usize| -> Result<u32, VerifyError> {
            match check_constant(index)? {
                BytecodeConstant::Type(type_index) => Ok(*type_index),
                _ => Err(VerifyError::new(format!(
                    "Constant {index} must be a type at pc {pc}"
                ))),
            }
        };
        let check_rk = |operand: u8| -> Result<(), VerifyError> {
            if operand & 0x80 != 0 {
                let index = usize::from(operand & 0x7F);
                if index >= proto.constants.len() {
                    Err(VerifyError::new(format!(
                        "Constant index {index} out of bounds at pc {pc}"
                    )))
                } else {
                    Ok(())
                }
            } else {
                check_reg(operand)
            }
        };
        let check_polarity = |value: u8| -> Result<(), VerifyError> {
            if value > 1 {
                Err(VerifyError::new(format!(
                    "Invalid polarity bit {value} at pc {pc}"
                )))
            } else {
                Ok(())
            }
        };
        let check_jump = |offset: i64| -> Result<(), VerifyError> {
            let target = pc as i64 + 1 + offset;
            if target < 0 || target >= code_count as i64 {
                Err(VerifyError::new(format!(
                    "Jump target out of bounds at pc {pc}"
                )))
            } else {
                Ok(())
            }
        };

        match opcode {
            c::OP_NOP => {}
            c::OP_MOVE => {
                check_reg(a)?;
                check_reg(b)?;
            }
            c::OP_LOADI => check_reg(a)?,
            c::OP_LOADK => {
                check_reg(a)?;
                check_constant(usize::from(instruction.bx()))?;
            }
            c::OP_LOADNIL => {
                check_reg(a)?;
                if b > 0 {
                    check_range(a, b)?;
                }
            }
            c::OP_LOADBOOL => {
                check_reg(a)?;
                if c != 0 && pc + 1 >= code_count {
                    return Err(VerifyError::new(format!(
                        "OP_LOADBOOL skip target out of bounds at pc {pc}"
                    )));
                }
            }
            c::OP_GETUPVAL | c::OP_SETUPVAL => {
                check_reg(a)?;
                if usize::from(b) >= proto.upvalues.len() {
                    return Err(VerifyError::new(format!(
                        "Upvalue index {b} out of bounds at pc {pc}"
                    )));
                }
            }
            c::OP_CLOSE => check_reg(a)?,
            c::OP_NEWARRAY | c::OP_NEWTABLE => check_reg(a)?,
            c::OP_NEWSTRUCT => {
                check_reg(a)?;
                check_type_constant(usize::from(instruction.bx()))?;
            }
            c::OP_NEWENUM => {
                check_reg(a)?;
                if b >= 128 {
                    return Err(VerifyError::new(format!(
                        "OP_NEWENUM constant index out of range at pc {pc}"
                    )));
                }
                let type_index = check_type_constant(usize::from(b))?;
                match types.types.get(type_index as usize) {
                    Some(BytecodeType::Enum { variants, .. }) => {
                        if usize::from(c) >= variants.len() {
                            return Err(VerifyError::new(format!(
                                "Enum variant index out of bounds at pc {pc}"
                            )));
                        }
                    }
                    _ => {
                        return Err(VerifyError::new(format!(
                            "OP_NEWENUM requires an enum type at pc {pc}"
                        )));
                    }
                }
            }
            c::OP_NEWTUPLE => {
                check_reg(a)?;
                check_reg(b)?;
                if c == 0 {
                    return Err(VerifyError::new(format!(
                        "OP_NEWTUPLE count must be at least 1 at pc {pc}"
                    )));
                }
                check_range(b, c)?;
            }
            c::OP_GETTAB | c::OP_SETTAB => {
                check_reg(a)?;
                check_reg(b)?;
                check_reg(c)?;
            }
            c::OP_GETI => {
                check_reg(a)?;
                check_reg(b)?;
            }
            c::OP_SETI => {
                check_reg(a)?;
                check_reg(c)?;
            }
            c::OP_GETFIELD => {
                check_reg(a)?;
                check_reg(b)?;
                check_string_constant(usize::from(c))?;
            }
            c::OP_SETFIELD => {
                check_reg(a)?;
                check_reg(c)?;
                check_string_constant(usize::from(b))?;
            }
            c::OP_SETLIST => {
                check_reg(a)?;
                check_reg(c)?;
                if b > 0 {
                    check_range(c, b)?;
                }
            }
            c::OP_SELF => {
                check_reg(a)?;
                check_reg(b)?;
                if usize::from(a) + 1 >= max_stack {
                    return Err(VerifyError::new(format!(
                        "OP_SELF destination pair out of bounds at pc {pc}"
                    )));
                }
                check_string_constant(usize::from(c))?;
            }
            c::OP_ADD | c::OP_SUB | c::OP_MUL | c::OP_DIV | c::OP_MOD => {
                check_reg(a)?;
                check_reg(b)?;
                check_rk(c)?;
            }
            c::OP_ADDI => {
                check_reg(a)?;
                check_reg(b)?;
            }
            c::OP_POW => {
                check_reg(a)?;
                check_reg(b)?;
                check_reg(c)?;
            }
            c::OP_UNM | c::OP_BNOT | c::OP_NOT | c::OP_LEN => {
                check_reg(a)?;
                check_reg(b)?;
            }
            c::OP_BAND | c::OP_BOR | c::OP_BXOR | c::OP_SHL | c::OP_SHR | c::OP_IN => {
                check_reg(a)?;
                check_reg(b)?;
                check_reg(c)?;
            }
            c::OP_CONCAT_N => {
                check_reg(a)?;
                check_reg(b)?;
                if c == 0 {
                    return Err(VerifyError::new(format!(
                        "OP_CONCAT_N count must be at least 1 at pc {pc}"
                    )));
                }
                check_range(b, c)?;
            }
            c::OP_EQ | c::OP_LT | c::OP_LE => {
                check_polarity(a)?;
                check_reg(b)?;
                check_rk(c)?;
            }
            c::OP_EQI | c::OP_LTI | c::OP_LEI => {
                check_polarity(a)?;
                check_reg(b)?;
            }
            c::OP_TEST => {
                check_reg(a)?;
                check_polarity(c)?;
            }
            c::OP_TESTSET => {
                check_reg(a)?;
                check_reg(b)?;
                check_polarity(c)?;
            }
            c::OP_COALESCE => {
                check_reg(a)?;
                check_reg(b)?;
            }
            c::OP_JMP => {
                let offset = i64::from(instruction.sj());
                if offset == 0 {
                    return Err(VerifyError::new(format!(
                        "OP_JMP offset must be non-zero at pc {pc}"
                    )));
                }
                check_jump(offset)?;
            }
            c::OP_FORPREP | c::OP_FORLOOP | c::OP_FORIN => {
                check_reg(a)?;
                if usize::from(a) + 3 >= max_stack {
                    return Err(VerifyError::new(format!(
                        "Loop register window out of bounds at pc {pc}"
                    )));
                }
                check_jump(i64::from(instruction.sbx()))?;
            }
            c::OP_CALL | c::OP_TAILCALL | c::OP_PCALL => {
                check_reg(a)?;
                if b > 0 {
                    check_range(a, b)?;
                }
            }
            c::OP_RETURN | c::OP_VARARG | c::OP_YIELD => check_reg(a)?,
            c::OP_IMPORT => {
                check_reg(a)?;
                check_string_constant(usize::from(instruction.bx()))?;
            }
            c::OP_ISTYPE | c::OP_CHECKTYPE => {
                check_reg(a)?;
                check_type_constant(usize::from(instruction.bx()))?;
            }
            c::OP_GETTAG | c::OP_ARRAYSPREAD => {
                check_reg(a)?;
                check_reg(b)?;
            }
            c::OP_CALL_ARR | c::OP_TAILCALL_ARR | c::OP_PCALL_ARR => {
                check_reg(a)?;
                check_reg(b)?;
                if opcode == c::OP_CALL_ARR && c > 1 {
                    return Err(VerifyError::new(format!(
                        "OP_CALL_ARR result flag must be 0 or 1 at pc {pc}"
                    )));
                }
            }
            c::OP_CLOSURE => {
                check_reg(a)?;
                if usize::from(instruction.bx()) >= proto.children.len() {
                    return Err(VerifyError::new(format!(
                        "Child prototype index out of bounds at pc {pc}"
                    )));
                }
            }
            _ => {
                return Err(VerifyError::new(format!(
                    "Invalid opcode 0x{opcode:02X} at pc {pc}"
                )));
            }
        }

        if FUSED_OPCODES.contains(&opcode) {
            let Some(next) = proto.code.get(pc + 1) else {
                return Err(VerifyError::new(format!(
                    "Fused opcode at pc {pc} is missing its trailing OP_JMP"
                )));
            };
            if Instruction(*next).opcode_raw() != c::OP_JMP {
                return Err(VerifyError::new(format!(
                    "Fused opcode at pc {pc} must be followed by OP_JMP"
                )));
            }
        }
    }

    let last = Instruction(*proto.code.last().expect("non-empty code")).opcode_raw();
    if last != c::OP_RETURN && last != c::OP_JMP {
        return Err(VerifyError::new(
            "Last instruction must be OP_RETURN or OP_JMP",
        ));
    }

    for child in &proto.children {
        verify_proto(child, types, strip_debug, Some(proto))?;
    }
    Ok(())
}
