use core::ptr::null_mut;

use elara::compiler::{
    Instruction, MemoryModuleLoader, OP_CLOSURE, OP_GETFIELD, OP_IMPORT, OP_NEWTABLE, OP_RETURN,
    OP_SETFIELD, ObjProto, ProtoContext, compile_source_with_loader, emit_module_sequence,
};
use elara::gc::GcAllocator;
use elara::value::{GcHeader, InternPool};

use super::proto::cleanup_proto_objects;

fn proto_code(proto: *mut ObjProto) -> Vec<Instruction> {
    // SAFETY: `proto` is a live prototype built by the module codegen.
    unsafe {
        if (*proto).code.is_null() || (*proto).code_count == 0 {
            Vec::new()
        } else {
            core::slice::from_raw_parts((*proto).code, (*proto).code_count as usize).to_vec()
        }
    }
}

pub fn compiler_encodes_module_prologue_imports_exports_and_epilogue() {
    let mut loader = MemoryModuleLoader::new();
    loader.insert_source(
        "lib/dep.ela",
        "export let base = 10\n\
export fn add(a: int, b: int) -> int { return a + b }\n\
export type Point = struct { x: int }\n",
    );
    let source = "\
import { base, add, Point } from \"lib/dep\"\n\
let p: Point = Point { x: 1 }\n\
export let answer = base\n\
export const LIMIT = 5\n\
export fn run(x: int) -> int { return add(x, 1) }\n";
    let compiled =
        compile_source_with_loader(source, &mut loader).expect("module codegen source compiles");

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let mut context = ProtoContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let proto = emit_module_sequence(&compiled, &mut context).expect("module sequence proto");
    let code = proto_code(proto);
    assert_eq!(code.first().expect("prologue").opcode_raw(), OP_NEWTABLE);
    assert_eq!(code.first().expect("prologue").a(), 0);
    assert!(
        code.iter()
            .any(|instruction| instruction.opcode_raw() == OP_IMPORT)
    );
    assert!(
        code.iter()
            .any(|instruction| instruction.opcode_raw() == OP_GETFIELD)
    );
    assert!(
        code.iter()
            .any(|instruction| instruction.opcode_raw() == OP_CLOSURE)
    );
    let export_stores = code
        .iter()
        .filter(|instruction| instruction.opcode_raw() == OP_SETFIELD && instruction.a() == 0)
        .count();
    assert_eq!(export_stores, 3);
    let epilogue = code.last().expect("epilogue");
    assert_eq!(epilogue.opcode_raw(), OP_RETURN);
    assert_eq!(epilogue.a(), 0);
    assert_eq!(epilogue.b(), 1);

    cleanup_proto_objects(&mut alloc, all_objects, &mut pool);
}
