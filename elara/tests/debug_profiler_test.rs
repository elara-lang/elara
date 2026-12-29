use core::ffi::{CStr, c_char, c_void};
use core::ptr::null_mut;

use elara::compiler::{Instruction, OP_CALL, OP_LOADI, OP_RETURN, ProtoContext};
use elara::gc::GcAllocator;
use elara::value::{GcHeader, InternPool, Value};
use elara::vm::{DebugEvent, ELARA_HOOK_LINE, Vm, format_dap_stack_trace};

#[allow(dead_code)]
#[path = "vm_cases/support.rs"]
mod support;

use support::{build_proto, cleanup_vm_objects};

unsafe fn c_string(pointer: *const u8) -> String {
    if pointer.is_null() {
        return String::new();
    }
    // SAFETY: Debug event string pointers are NUL-terminated during the hook.
    unsafe {
        CStr::from_ptr(pointer.cast::<c_char>())
            .to_string_lossy()
            .into_owned()
    }
}

#[test]
fn profiler_records_opcode_histogram_and_function_counters() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);

    let (inner_proto, outer_proto) = {
        let mut context = ProtoContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let inner_proto = build_proto(
            "inner",
            |builder, _| {
                builder.max_stack_size = 4;
                builder.emit(Instruction::make_asbx(OP_LOADI, 0, 7), 1);
                builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 1);
            },
            &mut context,
        );
        let outer_proto = build_proto(
            "outer",
            |builder, _| {
                builder.num_params = 1;
                builder.max_stack_size = 4;
                builder.emit(Instruction::make_asbx(OP_LOADI, 1, 99), 1);
                builder.emit(Instruction::make_abc(OP_CALL, 0, 1, 1), 1);
                builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 1);
            },
            &mut context,
        );
        (inner_proto, outer_proto)
    };

    {
        let mut vm = Vm::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let inner = vm.new_closure(inner_proto).expect("inner closure");
        let outer = vm.new_closure(outer_proto).expect("outer closure");
        vm.set_profiler(true);
        assert_eq!(
            vm.execute(outer, &[inner]).expect("profiled execute"),
            Value::from_i48(7)
        );
        {
            let debug = vm.debug_state();
            assert!(debug.profiler_enabled);
            assert_eq!(debug.opcode_counts[OP_LOADI as usize], 2);
            assert_eq!(debug.opcode_counts[OP_CALL as usize], 1);
            assert_eq!(debug.opcode_counts[OP_RETURN as usize], 2);
            let outer_counter = debug
                .fn_counters
                .iter()
                .find(|counter| counter.proto == outer_proto)
                .expect("outer counter");
            assert_eq!(outer_counter.calls, 1);
            assert_eq!(outer_counter.self_instructions, 3);
            assert_eq!(outer_counter.inclusive_instructions, 5);
            let inner_counter = debug
                .fn_counters
                .iter()
                .find(|counter| counter.proto == inner_proto)
                .expect("inner counter");
            assert_eq!(inner_counter.calls, 1);
            assert_eq!(inner_counter.self_instructions, 2);
            assert_eq!(inner_counter.inclusive_instructions, 2);
        }
        vm.set_profiler(false);
        let lookup = vm.debug_state().opcode_counts[OP_LOADI as usize];
        assert_eq!(
            vm.execute(outer, &[inner]).expect("unprofiled execute"),
            Value::from_i48(7)
        );
        assert_eq!(vm.debug_state().opcode_counts[OP_LOADI as usize], lookup);
    }

    cleanup_vm_objects(&mut alloc, all_objects, &mut pool);
}

struct DapContext {
    snapshot: Option<String>,
    checked: bool,
}

unsafe fn dap_hook(vm: &mut Vm<'_>, event: &DebugEvent, ud: *mut c_void) {
    if event.event != ELARA_HOOK_LINE || event.line != 11 {
        return;
    }
    // SAFETY: Event string pointers are valid during the hook.
    if unsafe { c_string(event.fn_name) } != "inner" {
        return;
    }
    // SAFETY: `ud` points to the stack `DapContext`.
    let context = unsafe { &mut *ud.cast::<DapContext>() };
    if context.checked {
        return;
    }
    context.checked = true;
    let escaped = vm.new_string(b"a\"b\\c\n\x01").expect("string local value");
    assert!(vm.debug_set_local(0, 2, escaped));
    assert!(vm.debug_set_local(0, 3, Value::from_f64(f64::INFINITY)));
    assert!(vm.debug_set_local(0, 4, Value::from_f64(f64::NAN)));
    context.snapshot = Some(format_dap_stack_trace(vm));
}

#[test]
fn dap_snapshot_is_valid_json_with_stack_frames_and_scopes() {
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
                builder.max_stack_size = 5;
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

    let snapshot;
    {
        let mut vm = Vm::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let inner = vm.new_closure(inner_proto).expect("inner closure");
        let outer = vm.new_closure(outer_proto).expect("outer closure");
        let mut context = DapContext {
            snapshot: None,
            checked: false,
        };
        vm.set_hook(
            Some(dap_hook),
            (&raw mut context).cast::<c_void>(),
            ELARA_HOOK_LINE,
            0,
        );
        assert_eq!(
            vm.execute(outer, &[inner]).expect("execute dap"),
            Value::from_i48(99)
        );
        assert!(context.checked);
        snapshot = context.snapshot.expect("snapshot");
        assert_eq!(
            format_dap_stack_trace(&vm),
            "{\"stackFrames\":[],\"scopes\":[]}"
        );
    }

    assert_valid_json(&snapshot);
    assert!(snapshot.contains(
        "\"id\":0,\"name\":\"inner\",\"source\":{\"name\":\"main.ela\",\"path\":\"main.ela\"},\"line\":11,\"column\":0,\"pc\":1"
    ));
    assert!(snapshot.contains(
        "\"id\":1,\"name\":\"outer\",\"source\":{\"name\":\"main.ela\",\"path\":\"main.ela\"},\"line\":6,\"column\":0,\"pc\":1"
    ));
    assert!(snapshot.contains("{\"name\":\"R0\",\"value\":\"99\",\"type\":\"int\"}"));
    assert!(snapshot.contains("{\"name\":\"R1\",\"value\":\"42\",\"type\":\"int\"}"));
    assert!(snapshot.contains(r#""name":"R2","value":"a\"b\\c\u000a\u0001","type":"string""#));
    assert!(snapshot.contains("{\"name\":\"R3\",\"value\":\"inf\",\"type\":\"float\"}"));
    assert!(snapshot.contains("{\"name\":\"R4\",\"value\":\"nan\",\"type\":\"float\"}"));

    cleanup_vm_objects(&mut alloc, all_objects, &mut pool);
}

fn assert_valid_json(text: &str) {
    let mut parser = JsonParser {
        bytes: text.as_bytes(),
        position: 0,
    };
    parser.skip_whitespace();
    assert!(parser.parse_value(), "invalid JSON: {text}");
    parser.skip_whitespace();
    assert_eq!(parser.position, parser.bytes.len(), "trailing JSON data");
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl JsonParser<'_> {
    fn skip_whitespace(&mut self) {
        while matches!(
            self.bytes.get(self.position),
            Some(b' ' | b'\n' | b'\r' | b'\t')
        ) {
            self.position += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.position).copied()
    }

    fn parse_value(&mut self) -> bool {
        self.skip_whitespace();
        match self.peek() {
            Some(b'{') => self.parse_object(),
            Some(b'[') => self.parse_array(),
            Some(b'"') => self.parse_string(),
            Some(b't') => self.parse_literal(b"true"),
            Some(b'f') => self.parse_literal(b"false"),
            Some(b'n') => self.parse_literal(b"null"),
            Some(b'-' | b'0'..=b'9') => self.parse_number(),
            _ => false,
        }
    }

    fn parse_object(&mut self) -> bool {
        self.position += 1;
        self.skip_whitespace();
        if self.peek() == Some(b'}') {
            self.position += 1;
            return true;
        }
        loop {
            self.skip_whitespace();
            if !self.parse_string() {
                return false;
            }
            self.skip_whitespace();
            if self.peek() != Some(b':') {
                return false;
            }
            self.position += 1;
            if !self.parse_value() {
                return false;
            }
            self.skip_whitespace();
            match self.peek() {
                Some(b',') => self.position += 1,
                Some(b'}') => {
                    self.position += 1;
                    return true;
                }
                _ => return false,
            }
        }
    }

    fn parse_array(&mut self) -> bool {
        self.position += 1;
        self.skip_whitespace();
        if self.peek() == Some(b']') {
            self.position += 1;
            return true;
        }
        loop {
            if !self.parse_value() {
                return false;
            }
            self.skip_whitespace();
            match self.peek() {
                Some(b',') => self.position += 1,
                Some(b']') => {
                    self.position += 1;
                    return true;
                }
                _ => return false,
            }
        }
    }

    fn parse_string(&mut self) -> bool {
        if self.peek() != Some(b'"') {
            return false;
        }
        self.position += 1;
        while let Some(byte) = self.peek() {
            self.position += 1;
            match byte {
                b'"' => return true,
                b'\\' => {
                    let Some(escape) = self.peek() else {
                        return false;
                    };
                    self.position += 1;
                    match escape {
                        b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => {}
                        b'u' => {
                            for _ in 0..4 {
                                if !matches!(
                                    self.peek(),
                                    Some(b'0'..=b'9' | b'a'..=b'f' | b'A'..=b'F')
                                ) {
                                    return false;
                                }
                                self.position += 1;
                            }
                        }
                        _ => return false,
                    }
                }
                0x00..=0x1F => return false,
                _ => {}
            }
        }
        false
    }

    fn parse_number(&mut self) -> bool {
        if self.peek() == Some(b'-') {
            self.position += 1;
        }
        if self.peek() == Some(b'0') {
            self.position += 1;
        } else {
            if !matches!(self.peek(), Some(b'1'..=b'9')) {
                return false;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.position += 1;
            }
        }
        if self.peek() == Some(b'.') {
            self.position += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return false;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.position += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.position += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.position += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return false;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.position += 1;
            }
        }
        true
    }

    fn parse_literal(&mut self, literal: &[u8]) -> bool {
        if self.bytes.get(self.position..self.position + literal.len()) == Some(literal) {
            self.position += literal.len();
            true
        } else {
            false
        }
    }
}
