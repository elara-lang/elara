use core::ptr::null_mut;

use elara::compiler::{
    Instruction, OP_CALL, OP_CALL_ARR, OP_LOADI, OP_NEWARRAY, OP_PCALL, OP_PCALL_ARR, OP_RETURN,
    OP_SETLIST, OP_TAILCALL, OP_TAILCALL_ARR, OP_YIELD, ProtoContext,
};
use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{GcHeader, InternPool, ObjTuple, ObjType, Value};
use elara::vm::{RaisedError, Vm};

use super::support::{build_proto, cleanup_vm_objects};

fn native_sum(_vm: &mut Vm<'_>, args: &[Value], data: usize) -> Result<Value, RaisedError> {
    let mut total = data as i64;
    for arg in args {
        if let Some(integer) = arg.to_i64() {
            total = total.wrapping_add(integer);
        }
    }
    Ok(Value::from_i48(total))
}

fn tuple_values(value: Value) -> Vec<Value> {
    assert!(value.is_obj_type(ObjType::Tuple), "expected tuple");
    // SAFETY: The value tag was verified as ObjType::Tuple.
    unsafe { (*value.as_obj().cast::<ObjTuple>()).values().to_vec() }
}

fn string_bytes(value: Value) -> Vec<u8> {
    assert!(value.is_obj_type(ObjType::String), "expected string");
    // SAFETY: The value tag was verified as ObjType::String.
    unsafe {
        (*value.as_obj().cast::<elara::value::ObjString>())
            .as_bytes()
            .to_vec()
    }
}

pub fn array_call_forms_handle_spread_and_open_top_conventions() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);

    let (
        call_arr_proto,
        tail_proto,
        tail_arr_proto,
        pcall_proto,
        pcall_arr_proto,
        open_top_proto,
        open_top_pcall_proto,
        yield_proto,
        pcall_yield_proto,
    ) = {
        let mut context = ProtoContext::new(&mut alloc, &mut all_objects, &mut pool, 0);

        let call_arr_proto = build_proto(
            "call_arr",
            |builder, _| {
                builder.num_params = 1;
                builder.max_stack_size = 6;
                let instructions = [
                    Instruction::make_abc(OP_NEWARRAY, 1, 0, 0),
                    Instruction::make_asbx(OP_LOADI, 2, 1),
                    Instruction::make_asbx(OP_LOADI, 3, 2),
                    Instruction::make_abc(OP_SETLIST, 1, 2, 2),
                    Instruction::make_abc(OP_CALL_ARR, 0, 1, 1),
                    Instruction::make_abc(OP_RETURN, 0, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let tail_proto = build_proto(
            "tail",
            |builder, _| {
                builder.num_params = 2;
                builder.max_stack_size = 4;
                let instructions = [
                    Instruction::make_asbx(OP_LOADI, 2, 5),
                    Instruction::make_abc(OP_TAILCALL, 0, 3, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let tail_arr_proto = build_proto(
            "tail_arr",
            |builder, _| {
                builder.num_params = 2;
                builder.max_stack_size = 3;
                builder.emit(Instruction::make_abc(OP_TAILCALL_ARR, 0, 1, 0), 1);
            },
            &mut context,
        );

        let pcall_proto = build_proto(
            "pcall",
            |builder, _| {
                builder.num_params = 1;
                builder.max_stack_size = 4;
                let instructions = [
                    Instruction::make_asbx(OP_LOADI, 1, 4),
                    Instruction::make_asbx(OP_LOADI, 2, 5),
                    Instruction::make_abc(OP_PCALL, 0, 3, 0),
                    Instruction::make_abc(OP_RETURN, 0, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let pcall_arr_proto = build_proto(
            "pcall_arr",
            |builder, _| {
                builder.num_params = 2;
                builder.max_stack_size = 3;
                let instructions = [
                    Instruction::make_abc(OP_PCALL_ARR, 0, 1, 0),
                    Instruction::make_abc(OP_RETURN, 0, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let open_top_proto = build_proto(
            "open_top",
            |builder, _| {
                builder.num_params = 1;
                builder.max_stack_size = 5;
                let instructions = [
                    Instruction::make_asbx(OP_LOADI, 1, 10),
                    Instruction::make_asbx(OP_LOADI, 2, 20),
                    Instruction::make_asbx(OP_LOADI, 3, 30),
                    Instruction::make_abc(OP_CALL, 0, 0, 1),
                    Instruction::make_abc(OP_RETURN, 0, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let open_top_pcall_proto = build_proto(
            "open_top_pcall",
            |builder, _| {
                builder.num_params = 1;
                builder.max_stack_size = 4;
                let instructions = [
                    Instruction::make_asbx(OP_LOADI, 1, 7),
                    Instruction::make_asbx(OP_LOADI, 2, 8),
                    Instruction::make_abc(OP_PCALL, 0, 0, 0),
                    Instruction::make_abc(OP_RETURN, 0, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let yield_proto = build_proto(
            "yield",
            |builder, _| {
                builder.max_stack_size = 3;
                let instructions = [
                    Instruction::make_asbx(OP_LOADI, 0, 55),
                    Instruction::make_abc(OP_YIELD, 0, 1, 0),
                    Instruction::make_asbx(OP_LOADI, 1, 0),
                    Instruction::make_abc(OP_RETURN, 1, 1, 0),
                ];
                for instruction in instructions {
                    builder.emit(instruction, 1);
                }
            },
            &mut context,
        );

        let pcall_yield_proto = build_proto(
            "pcall_yield",
            |builder, _| {
                builder.num_params = 1;
                builder.max_stack_size = 3;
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

        (
            call_arr_proto,
            tail_proto,
            tail_arr_proto,
            pcall_proto,
            pcall_arr_proto,
            open_top_proto,
            open_top_pcall_proto,
            yield_proto,
            pcall_yield_proto,
        )
    };

    {
        let mut vm = Vm::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let sum = vm.new_native("sum", native_sum, 0).expect("sum native");

        let call_arr = vm.new_closure(call_arr_proto).expect("call_arr closure");
        assert_eq!(
            vm.execute(call_arr, &[sum]).expect("CALL_ARR"),
            Value::from_i48(3)
        );

        let tail = vm.new_closure(tail_proto).expect("tail closure");
        assert_eq!(
            vm.execute(tail, &[sum, Value::from_i48(10)])
                .expect("TAILCALL"),
            Value::from_i48(15)
        );
        let tail_arr = vm.new_closure(tail_arr_proto).expect("tail_arr closure");
        let array = vm
            .new_array(&[Value::from_i48(2), Value::from_i48(3), Value::from_i48(4)])
            .expect("args array");
        assert_eq!(
            vm.execute(tail_arr, &[sum, array]).expect("TAILCALL_ARR"),
            Value::from_i48(9)
        );

        let pcall = vm.new_closure(pcall_proto).expect("pcall closure");
        let success = vm.execute(pcall, &[sum]).expect("PCALL success");
        assert_eq!(tuple_values(success), vec![Value::TRUE, Value::from_i48(9)]);
        let failure = vm
            .execute(pcall, &[Value::from_i48(1)])
            .expect("PCALL failure is caught");
        let values = tuple_values(failure);
        assert_eq!(values[0], Value::FALSE);
        assert_eq!(
            string_bytes(values[1]),
            b"Attempt to call a non-function value (int)"
        );

        let pcall_arr = vm.new_closure(pcall_arr_proto).expect("pcall_arr closure");
        let success = vm
            .execute(pcall_arr, &[sum, array])
            .expect("PCALL_ARR success");
        assert_eq!(tuple_values(success), vec![Value::TRUE, Value::from_i48(9)]);
        let empty = vm.new_array(&[]).expect("empty array");
        let failure = vm
            .execute(pcall_arr, &[Value::from_i48(2), empty])
            .expect("PCALL_ARR failure is caught");
        let values = tuple_values(failure);
        assert_eq!(values[0], Value::FALSE);
        assert_eq!(
            string_bytes(values[1]),
            b"Attempt to call a non-function value (int)"
        );

        let open_top = vm.new_closure(open_top_proto).expect("open_top closure");
        vm.open_top = 4;
        assert_eq!(
            vm.execute(open_top, &[sum]).expect("open-top CALL"),
            Value::from_i48(60)
        );

        let open_top_pcall = vm
            .new_closure(open_top_pcall_proto)
            .expect("open_top_pcall closure");
        vm.open_top = 3;
        let success = vm.execute(open_top_pcall, &[sum]).expect("open-top PCALL");
        assert_eq!(
            tuple_values(success),
            vec![Value::TRUE, Value::from_i48(15)]
        );

        let yield_closure = vm.new_closure(yield_proto).expect("yield closure");
        let yielded = vm
            .execute(yield_closure, &[])
            .expect_err("yield suspends execution");
        assert_eq!(yielded.status, ElaraStatus::Yield);
        assert_eq!(yielded.payload, Value::from_i48(55));

        let pcall_yield = vm
            .new_closure(pcall_yield_proto)
            .expect("pcall_yield closure");
        let yielded = vm
            .execute(pcall_yield, &[yield_closure])
            .expect_err("yield bypasses pcall");
        assert_eq!(yielded.status, ElaraStatus::Yield);
        assert_eq!(yielded.payload, Value::from_i48(55));
    }

    cleanup_vm_objects(&mut alloc, all_objects, &mut pool);
}
