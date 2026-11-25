use std::fmt::Write;

use crate::value::ObjString;

use super::opcode::{
    Instruction, OP_ADD, OP_ADDI, OP_ARRAYSPREAD, OP_BAND, OP_BNOT, OP_BOR, OP_BXOR, OP_CALL,
    OP_CALL_ARR, OP_CHECKTYPE, OP_CLOSE, OP_CLOSURE, OP_COALESCE, OP_CONCAT_N, OP_DIV, OP_EQ,
    OP_EQI, OP_FORIN, OP_FORLOOP, OP_FORPREP, OP_GETFIELD, OP_GETI, OP_GETTAB, OP_GETTAG,
    OP_GETUPVAL, OP_IMPORT, OP_IN, OP_ISTYPE, OP_JMP, OP_LE, OP_LEI, OP_LEN, OP_LOADBOOL, OP_LOADI,
    OP_LOADK, OP_LOADNIL, OP_LT, OP_LTI, OP_MOD, OP_MOVE, OP_MUL, OP_NEWARRAY, OP_NEWENUM,
    OP_NEWSTRUCT, OP_NEWTABLE, OP_NEWTUPLE, OP_NOP, OP_NOT, OP_PCALL, OP_PCALL_ARR, OP_POW,
    OP_RETURN, OP_SELF, OP_SETFIELD, OP_SETI, OP_SETLIST, OP_SETTAB, OP_SETUPVAL, OP_SHL, OP_SHR,
    OP_SUB, OP_TAILCALL, OP_TAILCALL_ARR, OP_TEST, OP_TESTSET, OP_UNM, OP_VARARG, OP_YIELD,
};
use super::proto::ObjProto;

fn register(index: u8) -> String {
    format!("R[{index}]")
}

fn upvalue(index: u8) -> String {
    format!("U[{index}]")
}

fn constant(index: u8) -> String {
    format!("K[{index}]")
}

fn rk(operand: u8) -> String {
    if operand & 0x80 != 0 {
        constant(operand & 0x7F)
    } else {
        register(operand)
    }
}

fn small_int(operand: u8) -> i64 {
    (operand as i8) as i64
}

pub fn disassemble_instruction(instruction: Instruction) -> String {
    let opcode = instruction.opcode_raw();
    let a = instruction.a();
    let b = instruction.b();
    let c = instruction.c();
    match opcode {
        OP_NOP => "OP_NOP".to_string(),
        OP_MOVE => format!("OP_MOVE {}, {}", register(a), register(b)),
        OP_LOADI => format!("OP_LOADI {}, {}", register(a), instruction.sbx()),
        OP_LOADK => format!("OP_LOADK {}, K[{}]", register(a), instruction.bx()),
        OP_LOADNIL => format!("OP_LOADNIL {}, {}", register(a), b),
        OP_LOADBOOL => format!("OP_LOADBOOL {}, {}, {}", register(a), b, c),
        OP_GETUPVAL => format!("OP_GETUPVAL {}, {}", register(a), upvalue(b)),
        OP_SETUPVAL => format!("OP_SETUPVAL {}, {}", upvalue(b), register(a)),
        OP_CLOSE => format!("OP_CLOSE {}", register(a)),
        OP_NEWARRAY => format!("OP_NEWARRAY {}, {}", register(a), b),
        OP_NEWTABLE => format!("OP_NEWTABLE {}, {}, {}", register(a), b, c),
        OP_NEWSTRUCT => format!("OP_NEWSTRUCT {}, K[{}]", register(a), instruction.bx()),
        OP_NEWENUM => format!("OP_NEWENUM {}, {}, {}", register(a), constant(b), c),
        OP_NEWTUPLE => format!("OP_NEWTUPLE {}, {}, {}", register(a), register(b), c),
        OP_GETTAB => format!(
            "OP_GETTAB {}, {}, {}",
            register(a),
            register(b),
            register(c)
        ),
        OP_SETTAB => format!(
            "OP_SETTAB {}, {}, {}",
            register(a),
            register(b),
            register(c)
        ),
        OP_GETI => format!("OP_GETI {}, {}, {}", register(a), register(b), c),
        OP_SETI => format!("OP_SETI {}, {}, {}", register(a), b, register(c)),
        OP_GETFIELD => format!(
            "OP_GETFIELD {}, {}, {}",
            register(a),
            register(b),
            constant(c)
        ),
        OP_SETFIELD => format!(
            "OP_SETFIELD {}, {}, {}",
            register(a),
            constant(b),
            register(c)
        ),
        OP_SETLIST => format!("OP_SETLIST {}, {}, {}", register(a), b, register(c)),
        OP_SELF => format!("OP_SELF {}, {}, {}", register(a), register(b), constant(c)),
        OP_ADD => format!("OP_ADD {}, {}, {}", register(a), register(b), rk(c)),
        OP_ADDI => format!("OP_ADDI {}, {}, {}", register(a), register(b), small_int(c)),
        OP_SUB => format!("OP_SUB {}, {}, {}", register(a), register(b), rk(c)),
        OP_MUL => format!("OP_MUL {}, {}, {}", register(a), register(b), rk(c)),
        OP_DIV => format!("OP_DIV {}, {}, {}", register(a), register(b), rk(c)),
        OP_MOD => format!("OP_MOD {}, {}, {}", register(a), register(b), rk(c)),
        OP_POW => format!("OP_POW {}, {}, {}", register(a), register(b), register(c)),
        OP_UNM => format!("OP_UNM {}, {}", register(a), register(b)),
        OP_BAND => format!("OP_BAND {}, {}, {}", register(a), register(b), register(c)),
        OP_BOR => format!("OP_BOR {}, {}, {}", register(a), register(b), register(c)),
        OP_BXOR => format!("OP_BXOR {}, {}, {}", register(a), register(b), register(c)),
        OP_SHL => format!("OP_SHL {}, {}, {}", register(a), register(b), register(c)),
        OP_SHR => format!("OP_SHR {}, {}, {}", register(a), register(b), register(c)),
        OP_BNOT => format!("OP_BNOT {}, {}", register(a), register(b)),
        OP_NOT => format!("OP_NOT {}, {}", register(a), register(b)),
        OP_LEN => format!("OP_LEN {}, {}", register(a), register(b)),
        OP_CONCAT_N => format!("OP_CONCAT_N {}, {}, {}", register(a), register(b), c),
        OP_IN => format!("OP_IN {}, {}, {}", register(a), register(b), register(c)),
        OP_EQ => format!("OP_EQ {}, {}, {}", a, register(b), rk(c)),
        OP_LT => format!("OP_LT {}, {}, {}", a, register(b), rk(c)),
        OP_LE => format!("OP_LE {}, {}, {}", a, register(b), rk(c)),
        OP_TEST => format!("OP_TEST {}, {}", register(a), c),
        OP_TESTSET => format!("OP_TESTSET {}, {}, {}", register(a), register(b), c),
        OP_COALESCE => format!("OP_COALESCE {}, {}", register(a), register(b)),
        OP_JMP => format!("OP_JMP {}", instruction.sj()),
        OP_FORPREP => format!("OP_FORPREP {}, {}", register(a), instruction.sbx()),
        OP_FORLOOP => format!("OP_FORLOOP {}, {}", register(a), instruction.sbx()),
        OP_FORIN => format!("OP_FORIN {}, {}", register(a), instruction.sbx()),
        OP_CALL => format!("OP_CALL {}, {}, {}", register(a), b, c),
        OP_TAILCALL => format!("OP_TAILCALL {}, {}, {}", register(a), b, c),
        OP_PCALL => format!("OP_PCALL {}, {}, {}", register(a), b, c),
        OP_RETURN => format!("OP_RETURN {}, {}", register(a), b),
        OP_VARARG => format!("OP_VARARG {}", register(a)),
        OP_YIELD => format!("OP_YIELD {}, {}", register(a), b),
        OP_IMPORT => format!("OP_IMPORT {}, K[{}]", register(a), instruction.bx()),
        OP_EQI => format!("OP_EQI {}, {}, {}", a, register(b), small_int(c)),
        OP_LTI => format!("OP_LTI {}, {}, {}", a, register(b), small_int(c)),
        OP_LEI => format!("OP_LEI {}, {}, {}", a, register(b), small_int(c)),
        OP_ISTYPE => format!("OP_ISTYPE {}, K[{}]", register(a), instruction.bx()),
        OP_CHECKTYPE => format!("OP_CHECKTYPE {}, K[{}]", register(a), instruction.bx()),
        OP_GETTAG => format!("OP_GETTAG {}, {}", register(a), register(b)),
        OP_ARRAYSPREAD => format!("OP_ARRAYSPREAD {}, {}", register(a), register(b)),
        OP_CALL_ARR => format!("OP_CALL_ARR {}, {}, {}", register(a), register(b), c),
        OP_TAILCALL_ARR => {
            format!("OP_TAILCALL_ARR {}, {}, {}", register(a), register(b), c)
        }
        OP_PCALL_ARR => format!("OP_PCALL_ARR {}, {}, {}", register(a), register(b), c),
        OP_CLOSURE => format!("OP_CLOSURE {}, P[{}]", register(a), instruction.bx()),
        _ => format!(
            "OP_UNKNOWN(0x{opcode:02X}) {}, {}, {}",
            register(a),
            register(b),
            register(c)
        ),
    }
}

fn proto_string(pointer: *mut ObjString) -> String {
    if pointer.is_null() {
        return "<none>".to_string();
    }
    // SAFETY: `pointer` is a live ObjString owned by the prototype.
    let bytes = unsafe { (*pointer).as_bytes() };
    String::from_utf8_lossy(bytes).into_owned()
}

pub fn disassemble_proto(proto: &ObjProto) -> String {
    let mut output = String::new();
    let _ = writeln!(
        output,
        "; function {} source={} params={} vararg={} stack={} flags=0x{:02X}",
        proto_string(proto.name),
        proto_string(proto.source_name),
        proto.num_params,
        proto.is_vararg,
        proto.max_stack_size,
        proto.flags
    );
    let instructions = if proto.code.is_null() || proto.code_count == 0 {
        &[][..]
    } else {
        // SAFETY: `proto.code` owns `code_count` initialized instructions.
        unsafe { core::slice::from_raw_parts(proto.code, proto.code_count as usize) }
    };
    for (pc, instruction) in instructions.iter().enumerate() {
        let line = proto.get_line(pc as u32);
        let _ = writeln!(
            output,
            "{pc:04} [line {line}] {}",
            disassemble_instruction(*instruction)
        );
    }
    output
}

fn proto_name(pointer: *mut ObjString) -> String {
    if pointer.is_null() {
        return String::new();
    }
    // SAFETY: Non-null prototype name pointers reference live strings.
    let bytes = unsafe { (*pointer).as_bytes() };
    String::from_utf8_lossy(bytes).into_owned()
}

unsafe fn render_proto_tree(proto: *mut ObjProto, fallback_source: &str, output: &mut String) {
    if proto.is_null() {
        return;
    }
    // SAFETY: `proto` points to a live prototype tree.
    let proto_ref = unsafe { &*proto };
    let name = proto_name(proto_ref.name);
    let name = if name.is_empty() {
        "<anonymous>".to_string()
    } else {
        name
    };
    let source = proto_name(proto_ref.source_name);
    let source = if source.is_empty() {
        fallback_source.to_string()
    } else {
        source
    };
    let _ = writeln!(
        output,
        "-- {name} ({source}) params={} max_stack={} upvals={}",
        proto_ref.num_params, proto_ref.max_stack_size, proto_ref.upvalue_count
    );
    let instructions = if proto_ref.code.is_null() || proto_ref.code_count == 0 {
        &[][..]
    } else {
        // SAFETY: `code` owns `code_count` initialized instructions.
        unsafe { core::slice::from_raw_parts(proto_ref.code, proto_ref.code_count as usize) }
    };
    for (pc, instruction) in instructions.iter().enumerate() {
        let _ = writeln!(
            output,
            "{pc}  {}  {}",
            proto_ref.get_line(pc as u32),
            disassemble_instruction(*instruction)
        );
    }
    if !proto_ref.protos.is_null() {
        for index in 0..proto_ref.proto_count as usize {
            // SAFETY: `protos` owns `proto_count` live child pointers.
            let child = unsafe { *proto_ref.protos.add(index) };
            // SAFETY: Child prototypes belong to the same live tree.
            unsafe {
                render_proto_tree(child, &source, output);
            }
        }
    }
}

#[must_use]
pub fn format_proto_tree(proto: &ObjProto, fallback_source: &str) -> String {
    let mut output = String::new();
    let pointer = (proto as *const ObjProto).cast_mut();
    // SAFETY: The caller supplied a live prototype reference.
    unsafe {
        render_proto_tree(pointer, fallback_source, &mut output);
    }
    output
}
