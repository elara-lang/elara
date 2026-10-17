pub const NO_JUMP: u32 = u32::MAX;
pub const ELARA_SBX_BIAS: i32 = 32767;
pub const ELARA_SJ_BIAS: i32 = 8_388_607;
pub const OPCODE_COUNT: usize = 68;
pub const ALL_OPCODES: [u8; OPCODE_COUNT] = [
    OP_NOP,
    OP_MOVE,
    OP_LOADI,
    OP_LOADK,
    OP_LOADNIL,
    OP_LOADBOOL,
    OP_GETUPVAL,
    OP_SETUPVAL,
    OP_CLOSE,
    OP_NEWARRAY,
    OP_NEWTABLE,
    OP_NEWSTRUCT,
    OP_NEWENUM,
    OP_NEWTUPLE,
    OP_GETTAB,
    OP_SETTAB,
    OP_GETI,
    OP_SETI,
    OP_GETFIELD,
    OP_SETFIELD,
    OP_SETLIST,
    OP_SELF,
    OP_ADD,
    OP_ADDI,
    OP_SUB,
    OP_MUL,
    OP_DIV,
    OP_MOD,
    OP_POW,
    OP_UNM,
    OP_BAND,
    OP_BOR,
    OP_BXOR,
    OP_SHL,
    OP_SHR,
    OP_BNOT,
    OP_NOT,
    OP_LEN,
    OP_CONCAT_N,
    OP_IN,
    OP_EQ,
    OP_LT,
    OP_LE,
    OP_TEST,
    OP_TESTSET,
    OP_COALESCE,
    OP_JMP,
    OP_FORPREP,
    OP_FORLOOP,
    OP_FORIN,
    OP_CALL,
    OP_TAILCALL,
    OP_PCALL,
    OP_RETURN,
    OP_VARARG,
    OP_YIELD,
    OP_IMPORT,
    OP_EQI,
    OP_LTI,
    OP_LEI,
    OP_ISTYPE,
    OP_CHECKTYPE,
    OP_GETTAG,
    OP_ARRAYSPREAD,
    OP_CALL_ARR,
    OP_TAILCALL_ARR,
    OP_PCALL_ARR,
    OP_CLOSURE,
];

pub const OPCODE_NAMES: [&str; OPCODE_COUNT] = [
    "OP_NOP",
    "OP_MOVE",
    "OP_LOADI",
    "OP_LOADK",
    "OP_LOADNIL",
    "OP_LOADBOOL",
    "OP_GETUPVAL",
    "OP_SETUPVAL",
    "OP_CLOSE",
    "OP_NEWARRAY",
    "OP_NEWTABLE",
    "OP_NEWSTRUCT",
    "OP_NEWENUM",
    "OP_NEWTUPLE",
    "OP_GETTAB",
    "OP_SETTAB",
    "OP_GETI",
    "OP_SETI",
    "OP_GETFIELD",
    "OP_SETFIELD",
    "OP_SETLIST",
    "OP_SELF",
    "OP_ADD",
    "OP_ADDI",
    "OP_SUB",
    "OP_MUL",
    "OP_DIV",
    "OP_MOD",
    "OP_POW",
    "OP_UNM",
    "OP_BAND",
    "OP_BOR",
    "OP_BXOR",
    "OP_SHL",
    "OP_SHR",
    "OP_BNOT",
    "OP_NOT",
    "OP_LEN",
    "OP_CONCAT_N",
    "OP_IN",
    "OP_EQ",
    "OP_LT",
    "OP_LE",
    "OP_TEST",
    "OP_TESTSET",
    "OP_COALESCE",
    "OP_JMP",
    "OP_FORPREP",
    "OP_FORLOOP",
    "OP_FORIN",
    "OP_CALL",
    "OP_TAILCALL",
    "OP_PCALL",
    "OP_RETURN",
    "OP_VARARG",
    "OP_YIELD",
    "OP_IMPORT",
    "OP_EQI",
    "OP_LTI",
    "OP_LEI",
    "OP_ISTYPE",
    "OP_CHECKTYPE",
    "OP_GETTAG",
    "OP_ARRAYSPREAD",
    "OP_CALL_ARR",
    "OP_TAILCALL_ARR",
    "OP_PCALL_ARR",
    "OP_CLOSURE",
];

#[must_use]
pub fn opcode_name(opcode: u8) -> &'static str {
    OPCODE_NAMES
        .get(opcode as usize)
        .copied()
        .unwrap_or("OP_UNKNOWN")
}

pub const OP_MOVE: u8 = 0x01;
pub const OP_LOADI: u8 = 0x02;
pub const OP_LOADK: u8 = 0x03;
pub const OP_LOADNIL: u8 = 0x04;
pub const OP_LOADBOOL: u8 = 0x05;
pub const OP_GETUPVAL: u8 = 0x06;
pub const OP_SETUPVAL: u8 = 0x07;
pub const OP_CLOSE: u8 = 0x08;
pub const OP_NEWARRAY: u8 = 0x09;
pub const OP_NEWTABLE: u8 = 0x0A;
pub const OP_NEWSTRUCT: u8 = 0x0B;
pub const OP_NEWENUM: u8 = 0x0C;
pub const OP_NEWTUPLE: u8 = 0x0D;
pub const OP_GETTAB: u8 = 0x0E;
pub const OP_SETTAB: u8 = 0x0F;
pub const OP_GETI: u8 = 0x10;
pub const OP_SETI: u8 = 0x11;
pub const OP_GETFIELD: u8 = 0x12;
pub const OP_SETFIELD: u8 = 0x13;
pub const OP_SETLIST: u8 = 0x14;
pub const OP_SELF: u8 = 0x15;
pub const OP_ADD: u8 = 0x16;
pub const OP_ADDI: u8 = 0x17;
pub const OP_SUB: u8 = 0x18;
pub const OP_MUL: u8 = 0x19;
pub const OP_DIV: u8 = 0x1A;
pub const OP_MOD: u8 = 0x1B;
pub const OP_POW: u8 = 0x1C;
pub const OP_UNM: u8 = 0x1D;
pub const OP_BAND: u8 = 0x1E;
pub const OP_BOR: u8 = 0x1F;
pub const OP_BXOR: u8 = 0x20;
pub const OP_SHL: u8 = 0x21;
pub const OP_SHR: u8 = 0x22;
pub const OP_BNOT: u8 = 0x23;
pub const OP_NOT: u8 = 0x24;
pub const OP_LEN: u8 = 0x25;
pub const OP_CONCAT_N: u8 = 0x26;
pub const OP_IN: u8 = 0x27;
pub const OP_NOP: u8 = 0x00;
pub const OP_JMP: u8 = 0x2E;
pub const OP_FORPREP: u8 = 0x2F;
pub const OP_FORLOOP: u8 = 0x30;
pub const OP_FORIN: u8 = 0x31;
pub const OP_CALL: u8 = 0x32;
pub const OP_TAILCALL: u8 = 0x33;
pub const OP_PCALL: u8 = 0x34;
pub const OP_RETURN: u8 = 0x35;
pub const OP_VARARG: u8 = 0x36;
pub const OP_YIELD: u8 = 0x37;
pub const OP_IMPORT: u8 = 0x38;
pub const OP_ISTYPE: u8 = 0x3C;
pub const OP_CHECKTYPE: u8 = 0x3D;
pub const OP_GETTAG: u8 = 0x3E;
pub const OP_ARRAYSPREAD: u8 = 0x3F;
pub const OP_CALL_ARR: u8 = 0x40;
pub const OP_TAILCALL_ARR: u8 = 0x41;
pub const OP_PCALL_ARR: u8 = 0x42;
pub const OP_CLOSURE: u8 = 0x43;
pub const OP_EQ: u8 = 0x28;
pub const OP_LT: u8 = 0x29;
pub const OP_LE: u8 = 0x2A;
pub const OP_TEST: u8 = 0x2B;
pub const OP_TESTSET: u8 = 0x2C;
pub const OP_COALESCE: u8 = 0x2D;
pub const OP_EQI: u8 = 0x39;
pub const OP_LTI: u8 = 0x3A;
pub const OP_LEI: u8 = 0x3B;

#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Instruction(pub u32);

impl Instruction {
    #[must_use]
    pub const fn make_abc(opcode: u8, a: u8, b: u8, c: u8) -> Self {
        Self((opcode as u32) | ((a as u32) << 8) | ((c as u32) << 16) | ((b as u32) << 24))
    }

    #[must_use]
    pub const fn make_abx(opcode: u8, a: u8, bx: u16) -> Self {
        Self((opcode as u32) | ((a as u32) << 8) | ((bx as u32) << 16))
    }

    #[must_use]
    pub const fn make_asbx(opcode: u8, a: u8, sbx: i32) -> Self {
        let biased = (sbx + ELARA_SBX_BIAS) as u32;
        Self((opcode as u32) | ((a as u32) << 8) | ((biased & 0xFFFF) << 16))
    }

    #[must_use]
    pub const fn make_sj(opcode: u8, sj: i32) -> Self {
        let biased = (sj + ELARA_SJ_BIAS) as u32;
        Self((opcode as u32) | ((biased & 0xFF_FFFF) << 8))
    }

    #[must_use]
    pub const fn opcode_raw(self) -> u8 {
        (self.0 & 0xFF) as u8
    }

    #[must_use]
    pub const fn a(self) -> u8 {
        ((self.0 >> 8) & 0xFF) as u8
    }

    #[must_use]
    pub const fn b(self) -> u8 {
        ((self.0 >> 24) & 0xFF) as u8
    }

    #[must_use]
    pub const fn c(self) -> u8 {
        ((self.0 >> 16) & 0xFF) as u8
    }

    #[must_use]
    pub const fn bx(self) -> u16 {
        ((self.0 >> 16) & 0xFFFF) as u16
    }

    #[must_use]
    pub const fn sbx(self) -> i32 {
        (((self.0 >> 16) & 0xFFFF) as i32) - ELARA_SBX_BIAS
    }

    #[must_use]
    pub const fn sj(self) -> i32 {
        (((self.0 >> 8) & 0xFF_FFFF) as i32) - ELARA_SJ_BIAS
    }

    pub fn patch_a(&mut self, a: u8) {
        self.0 = (self.0 & !(0xFF << 8)) | ((a as u32) << 8);
    }

    pub fn patch_b_c(&mut self, b: u8, c: u8) {
        self.0 = (self.0 & !(0xFF << 16) & !(0xFF << 24)) | ((c as u32) << 16) | ((b as u32) << 24);
    }

    pub fn patch_c(&mut self, c: u8) {
        self.0 = (self.0 & !(0xFF << 16)) | ((c as u32) << 16);
    }

    pub fn patch_sj(&mut self, sj: i32) {
        let opcode = self.opcode_raw();
        *self = Self::make_sj(opcode, sj);
    }
}
