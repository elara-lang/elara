use core::ptr::null_mut;

use crate::common::*;

use elara::compiler::{
    Instruction, OP_ARRAYSPREAD, OP_CALL, OP_CALL_ARR, OP_CLOSURE, OP_NEWARRAY, OP_NEWENUM,
    OP_NEWSTRUCT, OP_NEWTABLE, OP_NEWTUPLE, OP_PCALL, OP_PCALL_ARR, OP_RETURN, OP_SELF,
    OP_SETFIELD, OP_SETLIST, OP_SETTAB, OP_TAILCALL, ObjProto, PROTO_FLAG_METHOD, PcallKind,
    ProtoBuilder, ProtoContext, emit_call_sequence, emit_expr_sequence, emit_function_sequences,
    emit_pcall_sequence,
};
use elara::gc::GcAllocator;
use elara::value::{GcHeader, InternPool, ObjString};

use super::proto::cleanup_proto_objects;

fn proto_code(proto: *mut ObjProto) -> Vec<Instruction> {
    // SAFETY: `proto` is a live prototype built by the compiler codegen.
    unsafe {
        if (*proto).code.is_null() || (*proto).code_count == 0 {
            Vec::new()
        } else {
            core::slice::from_raw_parts((*proto).code, (*proto).code_count as usize).to_vec()
        }
    }
}

fn string_bytes(pointer: *mut ObjString) -> Vec<u8> {
    assert!(!pointer.is_null());
    // SAFETY: The prototype stores live ObjString names allocated by the pool.
    unsafe { (*pointer).as_bytes().to_vec() }
}

fn has_opcode(code: &[Instruction], opcode: u8) -> bool {
    code.iter()
        .any(|instruction| instruction.opcode_raw() == opcode)
}

pub fn compiler_emits_struct_enum_tuple_array_table_and_method_sequences() {
    let source = "\
type Point = struct { x: int, y: int }\n\
type Shape = enum { Circle(radius: int), Empty }\n\
fn target(a: int, b: int) -> int { return a + b }\n\
fn tail(x: int) -> int { return target(x, x) }\n\
fn guarded(x: int) -> int {\n\
    defer { 1 }\n\
    return target(x, x)\n\
}\n\
fn Point:shift(dx: int) -> Point { return Point { x: self.x + dx, y: self.y } }\n\
let arr = [1, 2]\n\
let p = Point { x: 1, y: 2 }\n\
let s = Shape.Circle(3)\n\
let t = (1, \"a\")\n\
let a = [0, ...arr, 3]\n\
let m = { a: 1, [\"key\"]: 2 }\n\
let r = target(1, 2)\n\
let spread_call = target(...arr)\n\
let called = p:shift(1)\n\
let protected = pcall(target, 1, 2)\n\
let protected_spread = pcall(target, ...arr)\n";
    let module = parse_ok(source);
    let compiled = elara::compiler::compile_module(&module).expect("aggregate source compiles");

    let tail = compiled.function("tail").expect("tail");
    assert!(tail.returns[0].tail_call);
    let guarded = compiled.function("guarded").expect("guarded");
    assert!(guarded.has_defer());
    assert!(!guarded.returns[0].tail_call);
    let shift = compiled.function("shift").expect("shift");
    assert_eq!(shift.method_type.as_deref(), Some("Point"));
    assert_eq!(compiled.pcalls.len(), 2);
    assert_eq!(compiled.pcalls[0].kind, PcallKind::Pcall);
    assert_eq!(compiled.pcalls[1].kind, PcallKind::PcallArr);
    let spread_call = compiled
        .calls
        .iter()
        .find(|call| call.arguments.iter().any(|arg| arg.spread))
        .expect("spread call metadata");
    let direct_call = compiled
        .calls
        .iter()
        .find(|call| call.arguments.len() == 2 && call.arguments.iter().all(|arg| !arg.spread))
        .expect("direct call metadata");

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let mut context = ProtoContext::new(&mut alloc, &mut all_objects, &mut pool, 0);

    let mut builder = ProtoBuilder::new("expressions");
    for (name, register) in [
        ("p", 1),
        ("s", 2),
        ("t", 3),
        ("a", 4),
        ("m", 5),
        ("r", 6),
        ("spread_call", 7),
        ("called", 8),
    ] {
        let init = find_var(&module, name)
            .init
            .as_ref()
            .expect("initializer expression");
        emit_expr_sequence(
            &mut builder,
            &mut context,
            &compiled.interface,
            init,
            register,
        )
        .expect("emit expression sequence");
    }
    emit_call_sequence(&mut builder, direct_call, 10);
    emit_call_sequence(&mut builder, spread_call, 11);
    emit_pcall_sequence(&mut builder, &compiled.pcalls[0], 12);
    emit_pcall_sequence(&mut builder, &compiled.pcalls[1], 13);
    let expression_proto = builder.build(&mut context).expect("expression proto");
    let expression_code = proto_code(expression_proto);
    for opcode in [
        OP_NEWSTRUCT,
        OP_NEWENUM,
        OP_NEWTUPLE,
        OP_NEWARRAY,
        OP_NEWTABLE,
        OP_SETLIST,
        OP_ARRAYSPREAD,
        OP_SETFIELD,
        OP_SETTAB,
        OP_SELF,
        OP_CALL,
        OP_CALL_ARR,
        OP_PCALL,
        OP_PCALL_ARR,
    ] {
        assert!(
            has_opcode(&expression_code, opcode),
            "missing opcode 0x{opcode:02X}"
        );
    }

    let module_proto =
        emit_function_sequences(&compiled, &mut context).expect("function sequences proto");
    let module_code = proto_code(module_proto);
    assert!(has_opcode(&module_code, OP_CLOSURE));
    assert!(has_opcode(&module_code, OP_SETFIELD));

    // SAFETY: `module_proto` is a live prototype with `proto_count` child
    // prototype pointers.
    let children = unsafe {
        if (*module_proto).protos.is_null() || (*module_proto).proto_count == 0 {
            Vec::new()
        } else {
            core::slice::from_raw_parts(
                (*module_proto).protos,
                (*module_proto).proto_count as usize,
            )
            .to_vec()
        }
    };
    assert_eq!(children.len(), compiled.functions.len());
    let mut saw_tail = false;
    let mut saw_guarded = false;
    let mut saw_method = false;
    for child in children {
        // SAFETY: `child` is a live child prototype.
        let name = unsafe { string_bytes((*child).name) };
        let code = proto_code(child);
        if name == b"tail" {
            saw_tail = true;
            assert!(has_opcode(&code, OP_TAILCALL));
            assert!(!has_opcode(&code, OP_RETURN));
        } else if name == b"guarded" {
            saw_guarded = true;
            assert!(has_opcode(&code, OP_RETURN));
            assert!(!has_opcode(&code, OP_TAILCALL));
        } else if name == b"shift" {
            saw_method = true;
            // SAFETY: `child` is a live prototype.
            assert_ne!(unsafe { (*child).flags } & PROTO_FLAG_METHOD, 0);
        }
    }
    assert!(saw_tail);
    assert!(saw_guarded);
    assert!(saw_method);

    cleanup_proto_objects(&mut alloc, all_objects, &mut pool);
}
