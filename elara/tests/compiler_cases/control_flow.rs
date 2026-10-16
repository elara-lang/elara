use core::ptr::null_mut;

use crate::common::*;

use elara::compiler::{
    CompiledLoopKind, Instruction, LoopControlKind, OP_CLOSE, OP_FORIN, OP_FORLOOP, OP_FORPREP,
    OP_JMP, OP_RETURN, OP_TEST, ObjProto, ProtoContext, emit_control_flow_function,
    emit_control_flow_module,
};
use elara::gc::GcAllocator;
use elara::value::{GcHeader, InternPool};

use super::proto::cleanup_proto_objects;

fn proto_code(proto: *mut ObjProto) -> Vec<Instruction> {
    // SAFETY: `proto` is a live prototype built by the control-flow emitter.
    unsafe {
        if (*proto).code.is_null() || (*proto).code_count == 0 {
            Vec::new()
        } else {
            core::slice::from_raw_parts((*proto).code, (*proto).code_count as usize).to_vec()
        }
    }
}

fn assert_jumps_in_range(code: &[Instruction]) {
    for (pc, instruction) in code.iter().enumerate() {
        if instruction.opcode_raw() == OP_JMP {
            let target = pc as i64 + 1 + i64::from(instruction.sj());
            assert!(
                target >= 0 && target < code.len() as i64,
                "jump at {pc} targets {target} outside {}",
                code.len()
            );
        }
    }
}

pub fn compiler_compiles_patterns_match_loops_and_defer_closing_on_all_exits() {
    let source = "\
var total = 0\n\
if total == 0 { total += 1 } else { total += 2 }\n\
while total < 10 {\n\
    total += 1\n\
    if total == 5 { continue }\n\
    break\n\
}\n\
loop { break }\n\
for i in 0..5 {\n\
    if i == 2 { break }\n\
    continue\n\
}\n\
for value in [1, 2, 3] {\n\
    total += value\n\
}\n\
fn flow(v: int) -> int {\n\
    defer { total += 1 }\n\
    {\n\
        defer { total += 2 }\n\
        if v > 0 { return v }\n\
    }\n\
    return 0\n\
}\n";
    let compiled = compile_source(source).expect("control-flow source compiles");
    assert_eq!(compiled.ifs.len(), 3);
    assert_eq!(compiled.loops.len(), 4);
    let kinds: Vec<_> = compiled
        .loops
        .iter()
        .map(|loop_expr| &loop_expr.kind)
        .collect();
    assert!(matches!(kinds[0], CompiledLoopKind::While { .. }));
    assert!(matches!(kinds[1], CompiledLoopKind::Loop));
    assert!(matches!(kinds[2], CompiledLoopKind::Range { .. }));
    assert!(matches!(kinds[3], CompiledLoopKind::Iterable { .. }));
    assert_eq!(
        compiled
            .loop_controls
            .iter()
            .map(|control| (control.kind, control.target_loop))
            .collect::<Vec<_>>(),
        [
            (LoopControlKind::Continue, 0),
            (LoopControlKind::Break, 0),
            (LoopControlKind::Break, 1),
            (LoopControlKind::Break, 2),
            (LoopControlKind::Continue, 2),
        ]
    );

    let flow = compiled.function("flow").expect("flow function");
    assert_eq!(flow.ifs.len(), 1);
    assert_eq!(flow.defers.len(), 2);
    assert_eq!(flow.returns.len(), 2);
    let return_orders: Vec<_> = flow
        .returns
        .iter()
        .map(|return_stmt| return_stmt.defer_order.clone())
        .collect();
    assert!(return_orders.contains(&vec![1, 0]));
    assert!(return_orders.contains(&vec![0]));
    for return_stmt in &flow.returns {
        assert!(return_stmt.close_register.is_some());
    }
    assert!(flow.type_checks.iter().any(|check| {
        check.boundary == elara::compiler::TypeCheckBoundary::FunctionParam
            && check.register == Some(0)
    }));
    assert!(flow.type_checks.iter().any(|check| {
        check.boundary == elara::compiler::TypeCheckBoundary::FunctionReturn
            && check.register == Some(0)
    }));

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let mut context = ProtoContext::new(&mut alloc, &mut all_objects, &mut pool, 0);

    let module_proto =
        emit_control_flow_module(&compiled, &mut context).expect("module control flow proto");
    let module_code = proto_code(module_proto);
    assert!(
        module_code
            .iter()
            .any(|instruction| instruction.opcode_raw() == OP_TEST)
    );
    assert!(
        module_code
            .iter()
            .any(|instruction| instruction.opcode_raw() == OP_FORPREP)
    );
    assert!(
        module_code
            .iter()
            .any(|instruction| instruction.opcode_raw() == OP_FORLOOP)
    );
    assert!(
        module_code
            .iter()
            .any(|instruction| instruction.opcode_raw() == OP_FORIN)
    );
    assert!(
        module_code
            .iter()
            .any(|instruction| instruction.opcode_raw() == OP_JMP)
    );
    assert_jumps_in_range(&module_code);

    let function_proto = emit_control_flow_function(&compiled, flow, &mut context)
        .expect("function control flow proto");
    let function_code = proto_code(function_proto);
    let close_indexes: Vec<_> = function_code
        .iter()
        .enumerate()
        .filter(|(_, instruction)| instruction.opcode_raw() == OP_CLOSE)
        .map(|(index, _)| index)
        .collect();
    let return_indexes: Vec<_> = function_code
        .iter()
        .enumerate()
        .filter(|(_, instruction)| instruction.opcode_raw() == OP_RETURN)
        .map(|(index, _)| index)
        .collect();
    assert_eq!(return_indexes.len(), 2);
    assert!(close_indexes.len() >= 2);
    for return_index in &return_indexes {
        assert!(
            close_indexes.iter().any(|close| close < return_index),
            "return at {return_index} must be preceded by OP_CLOSE"
        );
    }
    assert!(
        function_code
            .iter()
            .any(|instruction| instruction.opcode_raw() == OP_TEST)
    );
    assert_jumps_in_range(&function_code);

    super::pattern_codegen::check_pattern_match_codegen();

    cleanup_proto_objects(&mut alloc, all_objects, &mut pool);
}
