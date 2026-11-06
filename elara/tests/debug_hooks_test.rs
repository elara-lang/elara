use core::ffi::{CStr, c_char, c_void};
use core::ptr::null_mut;

use elara::compiler::{Instruction, OP_CALL, OP_LOADI, OP_RETURN, ProtoContext};
use elara::gc::GcAllocator;
use elara::value::{GcHeader, InternPool, Value};
use elara::vm::{DebugEvent, ELARA_HOOK_CALL, ELARA_HOOK_LINE, ELARA_HOOK_RET, Vm};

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
