pub const NO_JUMP: u32 = u32::MAX;
pub const ELARA_SBX_BIAS: i32 = 32767;
pub const ELARA_SJ_BIAS: i32 = 8_388_607;

pub const OP_MOVE: u8 = 0x01;
pub const OP_LOADI: u8 = 0x02;
pub const OP_LOADBOOL: u8 = 0x05;
pub const OP_LOADNIL: u8 = 0x04;
pub const OP_CLOSE: u8 = 0x08;
pub const OP_NOP: u8 = 0x00;
pub const OP_JMP: u8 = 0x2E;
pub const OP_FORPREP: u8 = 0x2F;
pub const OP_FORLOOP: u8 = 0x30;
pub const OP_FORIN: u8 = 0x31;
pub const OP_RETURN: u8 = 0x35;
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
