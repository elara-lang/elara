use core::ptr::null_mut;

use elara::compiler::{
    Instruction, OP_ADD, OP_ADDI, OP_EQI, OP_JMP, OP_LOADI, OP_MOD, OP_MOVE, OP_NEWTUPLE, OP_PCALL,
    OP_RETURN, OP_TAILCALL, ProtoContext,
};
use elara::gc::GcAllocator;
use elara::value::{GcHeader, InternPool, ObjString, ObjTuple, ObjType, Value};
use elara::vm::Vm;

use super::support::{build_proto, cleanup_vm_objects};

fn tuple_values(value: Value) -> Vec<Value> {
    assert!(value.is_obj_type(ObjType::Tuple), "expected tuple");
    // SAFETY: The value tag was verified as ObjType::Tuple.
    unsafe { (*value.as_obj().cast::<ObjTuple>()).values().to_vec() }
}

fn string_bytes(value: Value) -> Vec<u8> {
    assert!(value.is_obj_type(ObjType::String), "expected string");
    // SAFETY: The value tag was verified as ObjType::String.
    unsafe { (*value.as_obj().cast::<ObjString>()).as_bytes().to_vec() }
}

pub fn vm_tail_calls_reuse_frames_and_pcall_wraps_true_and_false_tuples() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);

    let (tail_proto, pair_proto, boom_proto, pcall_proto) = {
        let mut context = ProtoContext::new(&mut alloc, &mut all_objects, &mut pool, 0);

        let tail_proto = build_proto(
            "tail_sum",
            |builder, _| {
                builder.num_params = 3;
                builder.max_stack_size = 6;
                let instructions = [
                    Instruction::make_abc(OP_EQI, 1, 1, 0),
                    Instruction::make_sj(OP_JMP, 6),
                    Instruction::make_abc(OP_ADD, 4, 2, 1),
                    Instruction::make_abc(OP_ADDI, 5, 1, 0xFF),
                    Instruction::make_abc(OP_MOVE, 1, 0, 0),
                    Instruction::make_abc(OP_MOVE, 2, 5, 0),
                    Instruction::make_abc(OP_MOVE, 3, 4, 0),
                    Instruction::make_abc(OP_TAILCALL, 0, 4, 0),
                    Instruction::make_abc(OP_RETURN, 2, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let pair_proto = build_proto(
            "pair",
            |builder, _| {
                builder.max_stack_size = 3;
                let instructions = [
                    Instruction::make_asbx(OP_LOADI, 0, 7),
                    Instruction::make_asbx(OP_LOADI, 1, 8),
                    Instruction::make_abc(OP_NEWTUPLE, 2, 0, 2),
                    Instruction::make_abc(OP_RETURN, 2, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let boom_proto = build_proto(
            "boom",
            |builder, _| {
                builder.max_stack_size = 3;
                let instructions = [
                    Instruction::make_asbx(OP_LOADI, 0, 1),
                    Instruction::make_asbx(OP_LOADI, 1, 0),
                    Instruction::make_abc(OP_MOD, 2, 0, 1),
                    Instruction::make_abc(OP_RETURN, 2, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let pcall_proto = build_proto(
            "pcall_wrapper",
            |builder, _| {
                builder.num_params = 1;
                builder.max_stack_size = 2;
                let instructions = [
                    Instruction::make_abc(OP_PCALL, 0, 1, 0),
                    Instruction::make_abc(OP_RETURN, 0, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        (tail_proto, pair_proto, boom_proto, pcall_proto)
    };

    {
        let mut vm = Vm::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let tail = vm.new_closure(tail_proto).expect("tail closure");
        let count = 5000_i64;
        let result = vm
            .execute(tail, &[tail, Value::from_i48(count), Value::from_i48(0)])
            .expect("tail recursion");
        assert_eq!(result, Value::from_i48(count * (count + 1) / 2));
        assert_eq!(vm.frame_depth(), 0);
        assert_eq!(
            vm.max_frame_depth(),
            1,
            "tail calls must reuse the current frame"
        );

        let pair = vm.new_closure(pair_proto).expect("pair closure");
        let pcall = vm.new_closure(pcall_proto).expect("pcall closure");
        let wrapped = vm
            .execute(pcall, &[pair])
            .expect("pcall success wraps tuple");
        let outer = tuple_values(wrapped);
        assert_eq!(outer[0], Value::TRUE);
        assert_eq!(
            tuple_values(outer[1]),
            vec![Value::from_i48(7), Value::from_i48(8)]
        );

        let boom = vm.new_closure(boom_proto).expect("boom closure");
        let wrapped = vm.execute(pcall, &[boom]).expect("pcall failure is caught");
        let outer = tuple_values(wrapped);
        assert_eq!(outer[0], Value::FALSE);
        assert_eq!(string_bytes(outer[1]), b"Modulo by zero");
    }

    cleanup_vm_objects(&mut alloc, all_objects, &mut pool);
}
