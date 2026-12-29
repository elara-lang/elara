use core::ptr::{NonNull, null_mut};

use elara::compiler::{Instruction, LineRun, OP_EQ, OP_JMP, OP_LOADI, OP_RETURN, ObjProto};
use elara::gc::GcAllocator;
use elara::value::{GcHeader, InternPool, ObjType, Value};
use elara::vm::{ObjClosure, Vm};

fn run(code: &[Instruction]) -> Value {
    let mut alloc = GcAllocator::new();
    let mut all_objects = null_mut();
    let mut pool = InternPool::new(1);
    let line_runs = [LineRun {
        line: 1,
        count: code.len() as u32,
    }];
    let mut proto = ObjProto {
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
        line_run_count: 1,
        line_run_capacity: 1,
        const_count: 0,
        const_capacity: 0,
        proto_count: 0,
        proto_capacity: 0,
        num_params: 0,
        is_vararg: 0,
        max_stack_size: 3,
        upvalue_count: 0,
        flags: 0,
    };
    let mut closure = ObjClosure {
        header: GcHeader::new(ObjType::Closure, 0),
        proto: &raw mut proto,
        upvalue_count: 0,
        reserved: [0; 7],
        upvalues: null_mut(),
    };
    let callee = Value::from_obj(
        NonNull::new(&raw mut closure.header).expect("non-null"),
        ObjType::Closure,
    );
    let mut vm = Vm::new(&mut alloc, &mut all_objects, &mut pool, 0);
    vm.execute(callee, &[]).expect("fused branch execution")
}

fn branch_code(polarity: u8) -> [Instruction; 7] {
    [
        Instruction::make_asbx(OP_LOADI, 0, 5),
        Instruction::make_abc(OP_EQ, polarity, 0, 0),
        Instruction::make_sj(OP_JMP, 2),
        Instruction::make_asbx(OP_LOADI, 1, 1),
        Instruction::make_abc(OP_RETURN, 1, 1, 0),
        Instruction::make_asbx(OP_LOADI, 1, 2),
        Instruction::make_abc(OP_RETURN, 1, 1, 0),
    ]
}

pub fn fused_branches_consume_trailing_op_jmp() {
    assert_eq!(run(&branch_code(0)), Value::from_i48(1));
    assert_eq!(run(&branch_code(1)), Value::from_i48(2));

    let malformed = [
        Instruction::make_asbx(OP_LOADI, 0, 5),
        Instruction::make_abc(OP_EQ, 1, 0, 0),
    ];
    let mut alloc = GcAllocator::new();
    let mut all_objects = null_mut();
    let mut pool = InternPool::new(1);
    let line_runs = [LineRun { line: 1, count: 2 }];
    let mut proto = ObjProto {
        header: GcHeader::new(ObjType::Proto, 0),
        code: malformed.as_ptr() as *mut Instruction,
        ic_slots: null_mut(),
        constants: null_mut(),
        protos: null_mut(),
        upvalues: null_mut(),
        line_runs: line_runs.as_ptr() as *mut LineRun,
        source_name: null_mut(),
        name: null_mut(),
        code_count: malformed.len() as u32,
        code_capacity: malformed.len() as u32,
        line_run_count: 1,
        line_run_capacity: 1,
        const_count: 0,
        const_capacity: 0,
        proto_count: 0,
        proto_capacity: 0,
        num_params: 0,
        is_vararg: 0,
        max_stack_size: 2,
        upvalue_count: 0,
        flags: 0,
    };
    let mut closure = ObjClosure {
        header: GcHeader::new(ObjType::Closure, 0),
        proto: &raw mut proto,
        upvalue_count: 0,
        reserved: [0; 7],
        upvalues: null_mut(),
    };
    let callee = Value::from_obj(
        NonNull::new(&raw mut closure.header).expect("non-null"),
        ObjType::Closure,
    );
    let mut vm = Vm::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let error = vm.execute(callee, &[]).expect_err("missing trailing jump");
    assert_eq!(
        error.message,
        "Conditional opcode must be followed by OP_JMP"
    );
}
