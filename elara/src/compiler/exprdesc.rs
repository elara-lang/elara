use super::opcode::{
    Instruction, NO_JUMP, OP_COALESCE, OP_EQ, OP_EQI, OP_JMP, OP_LE, OP_LEI, OP_LT, OP_LTI,
    OP_TEST, OP_TESTSET,
};

pub const RK_CONST_BIT: u8 = 0x80;
pub const RK_MAX_CONSTANT: u16 = 127;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExprKind {
    Void,
    Nil,
    True,
    False,
    IntImm(i32),
    Const(u16),
    Local { reg: u8, is_const: bool },
    Upvalue { idx: u8, is_const: bool },
    Indexed { table_reg: u8, key_reg: u8 },
    Field { table_reg: u8, key_k: u8 },
    Jump { pc: u32 },
    Relocable { pc: u32 },
    NonReloc { reg: u8 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExprDesc {
    pub kind: ExprKind,
    pub patch_true: u32,
    pub patch_false: u32,
}

impl ExprDesc {
    #[must_use]
    pub const fn new(kind: ExprKind) -> Self {
        Self {
            kind,
            patch_true: NO_JUMP,
            patch_false: NO_JUMP,
        }
    }

    #[must_use]
    pub const fn void() -> Self {
        Self::new(ExprKind::Void)
    }

    #[must_use]
    pub const fn nil() -> Self {
        Self::new(ExprKind::Nil)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RkOperand {
    Register(u8),
    Constant(u8),
}

impl RkOperand {
    #[must_use]
    pub const fn encode(self) -> u8 {
        match self {
            Self::Register(register) => register,
            Self::Constant(index) => RK_CONST_BIT | index,
        }
    }

    #[must_use]
    pub const fn decode(raw: u8) -> Self {
        if raw & RK_CONST_BIT != 0 {
            Self::Constant(raw & 0x7F)
        } else {
            Self::Register(raw)
        }
    }
}

#[must_use]
pub const fn select_rk(register: u8, constant: Option<u16>) -> RkOperand {
    match constant {
        Some(index) if index <= RK_MAX_CONSTANT => RkOperand::Constant(index as u8),
        _ => RkOperand::Register(register),
    }
}

#[must_use]
pub const fn encode_small_int(value: i64) -> Option<u8> {
    if value >= -128 && value <= 127 {
        Some((value as i8) as u8)
    } else {
        None
    }
}

#[must_use]
pub const fn decode_small_int(operand: u8) -> i64 {
    (operand as i8) as i64
}

pub fn emit_jump(code: &mut Vec<Instruction>, head: u32) -> u32 {
    let pc = code.len() as u32;
    let delta = if head == NO_JUMP {
        0
    } else {
        pc as i32 - head as i32
    };
    code.push(Instruction::make_sj(OP_JMP, delta));
    pc
}

pub fn concat_jump_list(code: &mut [Instruction], first: u32, second: u32) -> u32 {
    if first == NO_JUMP {
        return second;
    }
    if second == NO_JUMP {
        return first;
    }
    let mut tail = first;
    loop {
        let delta = code[tail as usize].sj();
        if delta == 0 {
            break;
        }
        tail = (tail as i32 - delta) as u32;
    }
    let delta = tail as i32 - second as i32;
    code[tail as usize].patch_sj(delta);
    first
}

pub fn patch_jump_list_to_here(code: &mut [Instruction], head: u32) {
    let target_pc = code.len() as u32;
    patch_jump_list_to(code, head, target_pc);
}

pub fn patch_jump_list_to(code: &mut [Instruction], head: u32, target_pc: u32) {
    let mut pc = head;
    while pc != NO_JUMP {
        let delta = code[pc as usize].sj();
        let next = if delta == 0 {
            NO_JUMP
        } else {
            (pc as i32 - delta) as u32
        };
        let offset = target_pc as i64 - (pc as i64 + 1);
        code[pc as usize].patch_sj(offset as i32);
        pc = next;
    }
}

pub fn invert_condition(code: &mut [Instruction], desc: ExprDesc) -> Option<ExprDesc> {
    let ExprKind::Jump { pc } = desc.kind else {
        return None;
    };
    let instruction = code.get_mut(pc as usize)?;
    match instruction.opcode_raw() {
        OP_EQ | OP_LT | OP_LE | OP_EQI | OP_LTI | OP_LEI => {
            let polarity = instruction.a();
            instruction.patch_a(u8::from(polarity == 0));
        }
        OP_TEST | OP_TESTSET => {
            let polarity = instruction.c();
            instruction.patch_c(u8::from(polarity == 0));
        }
        OP_COALESCE => return None,
        _ => return None,
    }
    Some(ExprDesc {
        kind: desc.kind,
        patch_true: desc.patch_false,
        patch_false: desc.patch_true,
    })
}
