use core::ptr::null_mut;

use crate::common::*;

use elara::ast::{ExprKind, StmtKind};
use elara::compiler::{
    Instruction, OP_EQ, OP_EQI, OP_GETFIELD, OP_GETTAG, OP_ISTYPE, OP_JMP, OP_MOVE, OP_TEST,
    ObjProto, ProtoBuilder, ProtoContext, emit_match_sequence,
};
use elara::gc::GcAllocator;
use elara::value::{GcHeader, InternPool};

use super::proto::cleanup_proto_objects;

fn proto_code(proto: *mut ObjProto) -> Vec<Instruction> {
    // SAFETY: `proto` is a live prototype built by the match codegen.
    unsafe {
        if (*proto).code.is_null() || (*proto).code_count == 0 {
            Vec::new()
        } else {
            core::slice::from_raw_parts((*proto).code, (*proto).code_count as usize).to_vec()
        }
    }
}

fn has_opcode(code: &[Instruction], opcode: u8) -> bool {
    code.iter()
        .any(|instruction| instruction.opcode_raw() == opcode)
}

pub(super) fn check_pattern_match_codegen() {
    let source = "\
type Point = struct { x: int, y: int }\n\
type Shape = enum { Circle(radius: int), Empty }\n\
let shape = Shape.Circle(1)\n\
let matched = match shape {\n\
    Shape.Circle(radius) if radius > 0 => radius,\n\
    Shape.Empty => 0,\n\
    _ => 1,\n\
}\n\
let point = Point { x: 1, y: 2 }\n\
let sx = match point {\n\
    Point { x, y } => x,\n\
    _ => 0,\n\
}\n\
let number = 2\n\
let label = match number {\n\
    0 => \"zero\",\n\
    1 | 2 => \"small\",\n\
    n if n > 10 => \"big\",\n\
    _ => \"other\",\n\
}\n";
    let module = parse_ok(source);
    let compiled = elara::compiler::compile_module(&module).expect("match source compiles");

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let mut context = ProtoContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let mut builder = ProtoBuilder::new("matches");
    let mut emitted = 0usize;
    for statement in &module.statements {
        let StmtKind::Var(var) = &statement.kind else {
            continue;
        };
        let Some(init) = var.init.as_ref() else {
            continue;
        };
        let ExprKind::Match(match_expr) = &init.kind else {
            continue;
        };
        emit_match_sequence(
            &mut builder,
            &mut context,
            &compiled.interface,
            match_expr,
            1,
        )
        .expect("emit match sequence");
        emitted += 1;
    }
    assert_eq!(emitted, 3);
    let proto = builder.build(&mut context).expect("match proto");
    let code = proto_code(proto);
    for opcode in [
        OP_EQ,
        OP_EQI,
        OP_GETTAG,
        OP_ISTYPE,
        OP_GETFIELD,
        OP_TEST,
        OP_JMP,
        OP_MOVE,
    ] {
        assert!(
            has_opcode(&code, opcode),
            "missing match opcode 0x{opcode:02X}"
        );
    }
    for (pc, instruction) in code.iter().enumerate() {
        if instruction.opcode_raw() == OP_JMP {
            let target = pc as i64 + 1 + i64::from(instruction.sj());
            assert!(
                target >= 0 && target < code.len() as i64,
                "match jump at {pc} targets {target}"
            );
        }
    }

    cleanup_proto_objects(&mut alloc, all_objects, &mut pool);
}
