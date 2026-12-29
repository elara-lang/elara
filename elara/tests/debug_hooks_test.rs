use core::ffi::{CStr, c_char, c_void};
use core::ptr::null_mut;

use elara::compiler::{Instruction, OP_CALL, OP_EQ, OP_JMP, OP_LOADI, OP_RETURN, ProtoContext};
use elara::gc::GcAllocator;
use elara::value::{GcHeader, InternPool, Value};
use elara::vm::{
    DebugEvent, ELARA_HOOK_CALL, ELARA_HOOK_COUNT, ELARA_HOOK_LINE, ELARA_HOOK_RET, FrameInfo, Vm,
};

#[allow(dead_code)]
#[path = "vm_cases/support.rs"]
mod support;

use support::{build_proto, cleanup_vm_objects};

#[derive(Debug, Clone, PartialEq, Eq)]
struct LoggedEvent {
    event: u32,
    source: String,
    fn_name: String,
    line: u32,
    frame_depth: u32,
    pc: u32,
}

struct HookContext {
    inner: Value,
    reenter_once: bool,
    events: Vec<LoggedEvent>,
}

unsafe fn c_string(pointer: *const u8) -> String {
    if pointer.is_null() {
        return String::new();
    }
    // SAFETY: Debug event string pointers are NUL-terminated for the duration
    // of the hook call.
    unsafe {
        CStr::from_ptr(pointer.cast::<c_char>())
            .to_string_lossy()
            .into_owned()
    }
}

unsafe fn record_hook(vm: &mut Vm<'_>, event: &DebugEvent, ud: *mut c_void) {
    // SAFETY: `ud` points to the stack `HookContext` for the duration of
    // `vm.execute`.
    let context = unsafe { &mut *ud.cast::<HookContext>() };
    // SAFETY: Event string pointers are valid while the hook runs.
    let source = unsafe { c_string(event.source_name) };
    // SAFETY: Event string pointers are valid while the hook runs.
    let fn_name = unsafe { c_string(event.fn_name) };
    context.events.push(LoggedEvent {
        event: event.event,
        source,
        fn_name,
        line: event.line,
        frame_depth: event.frame_depth,
        pc: event.pc_offset,
    });
    if context.reenter_once {
        context.reenter_once = false;
        let inner = context.inner;
        let _ = vm.execute(inner, &[]);
    }
}

#[test]
fn line_call_and_ret_hooks_fire_in_order_and_suppress_reentrant_hooks() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);

    let (inner_proto, outer_proto) = {
        let mut context = ProtoContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let inner_proto = build_proto(
            "inner",
            |builder, _| {
                builder.source_name = "main.ela".to_string();
                builder.max_stack_size = 4;
                builder.emit(Instruction::make_asbx(OP_LOADI, 0, 7), 10);
                builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 11);
            },
            &mut context,
        );
        let outer_proto = build_proto(
            "outer",
            |builder, _| {
                builder.source_name = "main.ela".to_string();
                builder.num_params = 1;
                builder.max_stack_size = 4;
                builder.emit(Instruction::make_abc(OP_CALL, 0, 1, 1), 1);
                builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 2);
            },
            &mut context,
        );
        (inner_proto, outer_proto)
    };

    {
        let mut vm = Vm::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let inner = vm.new_closure(inner_proto).expect("inner closure");
        let outer = vm.new_closure(outer_proto).expect("outer closure");
        let mut context = HookContext {
            inner,
            reenter_once: true,
            events: Vec::new(),
        };
        vm.set_hook(
            Some(record_hook),
            (&raw mut context).cast::<c_void>(),
            ELARA_HOOK_CALL | ELARA_HOOK_RET | ELARA_HOOK_LINE,
            0,
        );
        assert_eq!(
            vm.execute(outer, &[inner]).expect("execute hooked"),
            Value::from_i48(7)
        );
        assert!(!vm.debug_state().in_hook);
        assert_eq!(
            context.events,
            vec![
                LoggedEvent {
                    event: ELARA_HOOK_CALL,
                    source: "main.ela".to_string(),
                    fn_name: "outer".to_string(),
                    line: 1,
                    frame_depth: 0,
                    pc: 0,
                },
                LoggedEvent {
                    event: ELARA_HOOK_LINE,
                    source: "main.ela".to_string(),
                    fn_name: "outer".to_string(),
                    line: 1,
                    frame_depth: 0,
                    pc: 0,
                },
                LoggedEvent {
                    event: ELARA_HOOK_CALL,
                    source: "main.ela".to_string(),
                    fn_name: "inner".to_string(),
                    line: 10,
                    frame_depth: 0,
                    pc: 0,
                },
                LoggedEvent {
                    event: ELARA_HOOK_LINE,
                    source: "main.ela".to_string(),
                    fn_name: "inner".to_string(),
                    line: 10,
                    frame_depth: 0,
                    pc: 0,
                },
                LoggedEvent {
                    event: ELARA_HOOK_LINE,
                    source: "main.ela".to_string(),
                    fn_name: "inner".to_string(),
                    line: 11,
                    frame_depth: 0,
                    pc: 1,
                },
                LoggedEvent {
                    event: ELARA_HOOK_RET,
                    source: "main.ela".to_string(),
                    fn_name: "inner".to_string(),
                    line: 11,
                    frame_depth: 0,
                    pc: 1,
                },
                LoggedEvent {
                    event: ELARA_HOOK_LINE,
                    source: "main.ela".to_string(),
                    fn_name: "outer".to_string(),
                    line: 2,
                    frame_depth: 0,
                    pc: 1,
                },
                LoggedEvent {
                    event: ELARA_HOOK_RET,
                    source: "main.ela".to_string(),
                    fn_name: "outer".to_string(),
                    line: 2,
                    frame_depth: 0,
                    pc: 1,
                },
            ]
        );
    }

    cleanup_vm_objects(&mut alloc, all_objects, &mut pool);
}

#[test]
fn stripped_debug_info_reports_line_zero_and_suppresses_line_hooks() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);

    let proto = {
        let mut context = ProtoContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        build_proto(
            "",
            |builder, _| {
                builder.max_stack_size = 4;
                builder.code = vec![
                    Instruction::make_asbx(OP_LOADI, 0, 5),
                    Instruction::make_abc(OP_RETURN, 0, 1, 0),
                ];
            },
            &mut context,
        )
    };

    {
        let mut vm = Vm::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let closure = vm.new_closure(proto).expect("closure");
        let mut context = HookContext {
            inner: closure,
            reenter_once: false,
            events: Vec::new(),
        };
        vm.set_hook(
            Some(record_hook),
            (&raw mut context).cast::<c_void>(),
            ELARA_HOOK_CALL | ELARA_HOOK_RET | ELARA_HOOK_LINE,
            0,
        );
        assert_eq!(
            vm.execute(closure, &[]).expect("execute stripped"),
            Value::from_i48(5)
        );
        assert_eq!(
            context.events,
            vec![
                LoggedEvent {
                    event: ELARA_HOOK_CALL,
                    source: String::new(),
                    fn_name: "<anonymous>".to_string(),
                    line: 0,
                    frame_depth: 0,
                    pc: 0,
                },
                LoggedEvent {
                    event: ELARA_HOOK_RET,
                    source: String::new(),
                    fn_name: "<anonymous>".to_string(),
                    line: 0,
                    frame_depth: 0,
                    pc: 1,
                },
            ]
        );
    }

    cleanup_vm_objects(&mut alloc, all_objects, &mut pool);
}

struct CountContext {
    events: Vec<(u32, u32)>,
}

unsafe fn count_hook(_vm: &mut Vm<'_>, event: &DebugEvent, ud: *mut c_void) {
    // SAFETY: `ud` points to the stack `CountContext` during execution.
    let context = unsafe { &mut *ud.cast::<CountContext>() };
    context.events.push((event.event, event.pc_offset));
}

#[test]
fn count_hook_fires_at_exact_dispatched_instruction_intervals() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);

    let (linear_proto, fused_proto) = {
        let mut context = ProtoContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let linear_proto = build_proto(
            "linear",
            |builder, _| {
                builder.max_stack_size = 5;
                for (register, value) in [(0, 1), (1, 2), (2, 3), (3, 4)] {
                    builder.emit(Instruction::make_asbx(OP_LOADI, register, value), 1);
                }
                builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 1);
            },
            &mut context,
        );
        let fused_proto = build_proto(
            "fused",
            |builder, _| {
                builder.max_stack_size = 4;
                builder.emit(Instruction::make_asbx(OP_LOADI, 0, 1), 1);
                builder.emit(Instruction::make_abc(OP_EQ, 1, 0, 0), 1);
                builder.emit(Instruction::make_sj(OP_JMP, 0), 1);
                builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 1);
            },
            &mut context,
        );
        (linear_proto, fused_proto)
    };

    {
        let mut vm = Vm::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let linear = vm.new_closure(linear_proto).expect("linear closure");
        let fused = vm.new_closure(fused_proto).expect("fused closure");
        let mut context = CountContext { events: Vec::new() };
        vm.set_hook(
            Some(count_hook),
            (&raw mut context).cast::<c_void>(),
            ELARA_HOOK_COUNT,
            2,
        );
        assert_eq!(vm.debug_state().count_interval, 2);
        assert_eq!(vm.debug_state().count_remaining, 2);
        assert_eq!(
            vm.execute(linear, &[]).expect("execute linear"),
            Value::from_i48(1)
        );
        assert_eq!(
            context.events,
            vec![(ELARA_HOOK_COUNT, 1), (ELARA_HOOK_COUNT, 3)]
        );
        assert_eq!(vm.debug_state().count_remaining, 1);

        context.events.clear();
        vm.set_hook(
            Some(count_hook),
            (&raw mut context).cast::<c_void>(),
            ELARA_HOOK_COUNT,
            0,
        );
        assert_eq!(vm.debug_state().count_interval, 1);
        assert_eq!(vm.debug_state().count_remaining, 1);
        assert_eq!(
            vm.execute(linear, &[]).expect("execute interval one"),
            Value::from_i48(1)
        );
        assert_eq!(
            context.events,
            vec![
                (ELARA_HOOK_COUNT, 0),
                (ELARA_HOOK_COUNT, 1),
                (ELARA_HOOK_COUNT, 2),
                (ELARA_HOOK_COUNT, 3),
                (ELARA_HOOK_COUNT, 4),
            ]
        );

        context.events.clear();
        vm.set_hook(
            Some(count_hook),
            (&raw mut context).cast::<c_void>(),
            ELARA_HOOK_COUNT,
            2,
        );
        assert_eq!(
            vm.execute(fused, &[]).expect("execute fused"),
            Value::from_i48(1)
        );
        assert_eq!(context.events, vec![(ELARA_HOOK_COUNT, 1)]);
        assert_eq!(vm.debug_state().count_remaining, 1);

        vm.set_hook(None, null_mut(), ELARA_HOOK_COUNT, 2);
        assert_eq!(vm.debug_state().hook_mask, 0);
        assert_eq!(vm.debug_state().count_interval, 0);
        assert_eq!(vm.debug_state().count_remaining, 0);
    }

    cleanup_vm_objects(&mut alloc, all_objects, &mut pool);
}

struct FrameContext {
    checked: bool,
}

unsafe fn frame_hook(vm: &mut Vm<'_>, event: &DebugEvent, ud: *mut c_void) {
    if event.event != ELARA_HOOK_LINE || event.line != 11 {
        return;
    }
    // SAFETY: Event string pointers are valid while the hook runs.
    let fn_name = unsafe { c_string(event.fn_name) };
    if fn_name != "inner" {
        return;
    }
    // SAFETY: `ud` points to the stack `FrameContext` during execution.
    let context = unsafe { &mut *ud.cast::<FrameContext>() };
    if context.checked {
        return;
    }
    context.checked = true;

    let info0 = vm.debug_get_frame(0).expect("inner frame");
    assert_eq!(info0.line, 11);
    assert_eq!(info0.num_params, 1);
    assert_eq!(info0.num_locals, 4);
    assert_eq!(info0.is_tail_call, 0);
    assert_eq!(info0.is_native, 0);
    // SAFETY: `info0.source_name` is a valid NUL-terminated string.
    assert_eq!(unsafe { c_string(info0.source_name) }, "main.ela");

    let info1 = vm.debug_get_frame(1).expect("outer frame");
    assert_eq!(info1.line, 6);
    assert_eq!(info1.num_params, 1);
    assert_eq!(info1.num_locals, 4);
    assert_eq!(info1.is_tail_call, 0);
    assert!(vm.debug_get_frame(2).is_none());

    let mut raw_info = FrameInfo::EMPTY;
    // SAFETY: `raw_info` is valid writable storage.
    unsafe {
        assert!(vm.elara_debug_get_frame(0, &raw mut raw_info));
    }
    assert_eq!(raw_info, info0);
    // SAFETY: Null pointers are rejected before writing.
    unsafe {
        assert!(!vm.elara_debug_get_frame(0, null_mut()));
        assert!(!vm.elara_debug_get_frame(5, &raw mut raw_info));
    }

    assert_eq!(vm.debug_get_local(0, 0), Some(Value::from_i48(99)));
    assert_eq!(vm.debug_get_local(0, 1), Some(Value::from_i48(42)));
    assert_eq!(vm.debug_get_local(0, 2), Some(Value::NIL));
    assert_eq!(vm.debug_get_local(0, 4), None);
    assert_eq!(vm.debug_get_local(3, 0), None);
    let mut out = Value::NIL;
    // SAFETY: `out` is valid writable storage.
    unsafe {
        assert!(vm.elara_debug_get_local(0, 0, &raw mut out));
    }
    assert_eq!(out, Value::from_i48(99));
    // SAFETY: Null pointers and out-of-range registers are rejected before writing.
    unsafe {
        assert!(!vm.elara_debug_get_local(0, 4, &raw mut out));
        assert!(!vm.elara_debug_get_local(0, 0, null_mut()));
    }

    assert!(vm.debug_set_local(0, 2, Value::from_i48(77)));
    assert_eq!(vm.debug_get_local(0, 2), Some(Value::from_i48(77)));
    assert!(vm.elara_debug_set_local(0, 0, Value::from_i48(55)));
    assert_eq!(vm.debug_get_local(0, 0), Some(Value::from_i48(55)));
    assert!(!vm.debug_set_local(0, 4, Value::NIL));
    assert!(!vm.debug_set_local(4, 0, Value::NIL));

    assert!(vm.debug_set_local(1, 1, Value::from_i48(123)));
    assert_eq!(vm.debug_get_local(1, 1), Some(Value::from_i48(123)));
}

#[test]
fn frame_info_and_local_get_set_read_and_write_live_registers_with_bounds_checks() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);

    let (inner_proto, outer_proto) = {
        let mut context = ProtoContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let inner_proto = build_proto(
            "inner",
            |builder, _| {
                builder.source_name = "main.ela".to_string();
                builder.num_params = 1;
                builder.max_stack_size = 4;
                builder.emit(Instruction::make_asbx(OP_LOADI, 1, 42), 10);
                builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 11);
            },
            &mut context,
        );
        let outer_proto = build_proto(
            "outer",
            |builder, _| {
                builder.source_name = "main.ela".to_string();
                builder.num_params = 1;
                builder.max_stack_size = 4;
                builder.emit(Instruction::make_asbx(OP_LOADI, 1, 99), 5);
                builder.emit(Instruction::make_abc(OP_CALL, 0, 2, 1), 6);
                builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 7);
            },
            &mut context,
        );
        (inner_proto, outer_proto)
    };

    {
        let mut vm = Vm::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let inner = vm.new_closure(inner_proto).expect("inner closure");
        let outer = vm.new_closure(outer_proto).expect("outer closure");
        let mut context = FrameContext { checked: false };
        vm.set_hook(
            Some(frame_hook),
            (&raw mut context).cast::<c_void>(),
            ELARA_HOOK_LINE,
            0,
        );
        assert_eq!(
            vm.execute(outer, &[inner])
                .expect("execute with introspection"),
            Value::from_i48(55)
        );
        assert!(context.checked);
    }

    cleanup_vm_objects(&mut alloc, all_objects, &mut pool);
}
