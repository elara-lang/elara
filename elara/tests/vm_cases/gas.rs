use core::ptr::{NonNull, null_mut};

use elara::compiler::{
    DeferFailure, DeferRuntime, Instruction, OP_ADD, OP_CALL, OP_FORLOOP, OP_FORPREP, OP_JMP,
    OP_LOADI, OP_PCALL, OP_RETURN, ProtoContext,
};
use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{GcHeader, InternPool, ObjType, Value};
use elara::vm::{RaisedError, Vm};

use super::support::{build_proto, cleanup_vm_objects};

fn native_seven(_vm: &mut Vm<'_>, _args: &[Value], _data: usize) -> Result<Value, RaisedError> {
    Ok(Value::from_i48(7))
}

fn assert_gas_error(result: Result<Value, RaisedError>) {
    let error = result.expect_err("expected gas exhaustion");
    assert_eq!(error.status, ElaraStatus::ErrGas);
    assert_eq!(error.message, "Execution gas limit exhausted");
}

pub fn vm_gas_accounting_halts_on_backward_jumps_loops_and_calls() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);

    let (spin_proto, loop_proto, call_proto) = {
        let mut context = ProtoContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let spin_proto = build_proto(
            "spin",
            |builder, _| {
                builder.max_stack_size = 1;
                builder.emit(Instruction::make_sj(OP_JMP, -1), 1);
            },
            &mut context,
        );
        let loop_proto = build_proto(
            "loop",
            |builder, _| {
                builder.max_stack_size = 6;
                let instructions = [
                    Instruction::make_asbx(OP_LOADI, 0, 0),
                    Instruction::make_asbx(OP_LOADI, 1, 10),
                    Instruction::make_asbx(OP_LOADI, 2, 1),
                    Instruction::make_asbx(OP_LOADI, 3, 0),
                    Instruction::make_asbx(OP_LOADI, 4, 0),
                    Instruction::make_asbx(OP_FORPREP, 0, 2),
                    Instruction::make_abc(OP_ADD, 4, 4, 0),
                    Instruction::make_asbx(OP_FORLOOP, 0, -2),
                    Instruction::make_abc(OP_RETURN, 4, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );
        let call_proto = build_proto(
            "call",
            |builder, _| {
                builder.num_params = 1;
                builder.max_stack_size = 2;
                builder.emit(Instruction::make_abc(OP_CALL, 0, 1, 1), 1);
                builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 1);
            },
            &mut context,
        );
        (spin_proto, loop_proto, call_proto)
    };

    {
        let mut vm = Vm::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let spin = vm.new_closure(spin_proto).expect("spin closure");
        vm.set_gas_limit(5);
        assert_gas_error(vm.execute(spin, &[]));
        assert!(vm.gas_remaining() <= 0);

        let looped = vm.new_closure(loop_proto).expect("loop closure");
        vm.set_gas_limit(3);
        assert_gas_error(vm.execute(looped, &[]));
        assert!(vm.gas_remaining() <= 0);

        let native = vm.new_native("seven", native_seven, 0).expect("native");
        let call = vm.new_closure(call_proto).expect("call closure");
        vm.set_gas_limit(2);
        assert_eq!(
            vm.execute(call, &[native]).expect("call within gas"),
            Value::from_i48(7)
        );
        assert_eq!(vm.gas_remaining(), 1);
        vm.set_gas_limit(1);
        assert_gas_error(vm.execute(call, &[native]));
        assert!(vm.gas_remaining() <= 0);

        vm.set_gas_limit(0);
        assert_eq!(vm.gas_remaining(), -1);
        assert_eq!(
            vm.execute(call, &[native]).expect("unlimited gas call"),
            Value::from_i48(7)
        );
    }

    cleanup_vm_objects(&mut alloc, all_objects, &mut pool);
}

pub fn gas_exhaustion_bypasses_pcall_and_skips_defer_hooks() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);

    let (spin_proto, pcall_proto) = {
        let mut context = ProtoContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let spin_proto = build_proto(
            "spin",
            |builder, _| {
                builder.max_stack_size = 1;
                builder.emit(Instruction::make_sj(OP_JMP, -1), 1);
            },
            &mut context,
        );
        let pcall_proto = build_proto(
            "pcall_wrapper",
            |builder, _| {
                builder.num_params = 1;
                builder.max_stack_size = 2;
                builder.emit(Instruction::make_abc(OP_PCALL, 0, 1, 0), 1);
                builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 1);
            },
            &mut context,
        );
        (spin_proto, pcall_proto)
    };

    {
        let mut vm = Vm::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let spin = vm.new_closure(spin_proto).expect("spin closure");
        let pcall = vm.new_closure(pcall_proto).expect("pcall closure");
        vm.set_gas_limit(4);
        assert_gas_error(vm.execute(pcall, &[spin]));
        assert_eq!(vm.gas_remaining(), 0);
    }

    let mut block_header = GcHeader::new(ObjType::Closure, 0);
    let block = Value::from_obj(
        NonNull::new(&raw mut block_header).expect("non-null"),
        ObjType::Closure,
    );
    let mut calls = 0usize;
    let mut invoke = |_: Value, _: &[Value]| -> Result<Value, DeferFailure> {
        calls += 1;
        Ok(Value::NIL)
    };
    let mut runtime = DeferRuntime::new();
    runtime.enter_frame();
    runtime.push_block(block);
    runtime.enter_scope();
    runtime.push_block(block);
    let failure = DeferFailure::new(
        ElaraStatus::ErrGas,
        "Execution gas limit exhausted",
        Value::NIL,
    );
    let returned = runtime
        .unwind_to_host(failure.clone(), &mut invoke)
        .expect_err("gas limit bypasses defers");
    assert_eq!(returned, failure);
    assert_eq!(calls, 0);
    assert_eq!(runtime.frame_depth(), 0);
    assert_eq!(runtime.scope_depth(), 0);

    cleanup_vm_objects(&mut alloc, all_objects, &mut pool);
}
