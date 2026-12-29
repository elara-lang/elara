use core::ffi::c_void;
use core::ptr::null_mut;
use std::fmt::Write;

use crate::compiler::ObjProto;
use crate::types::runtime::{value_enum_name, value_struct_name, value_type_name};
use crate::value::{ObjString, ObjType, Value};

use super::runtime::Vm;

pub const ELARA_HOOK_CALL: u32 = 1 << 0;
pub const ELARA_HOOK_RET: u32 = 1 << 1;
pub const ELARA_HOOK_LINE: u32 = 1 << 2;
pub const ELARA_HOOK_COUNT: u32 = 1 << 3;

const ANONYMOUS_NAME: &[u8] = b"<anonymous>\0";

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameInfo {
    pub source_name: *const u8,
    pub line: u32,
    pub num_params: u16,
    pub num_locals: u16,
    pub is_tail_call: u8,
    pub is_native: u8,
}

impl FrameInfo {
    pub const EMPTY: Self = Self {
        source_name: core::ptr::null(),
        line: 0,
        num_params: 0,
        num_locals: 0,
        is_tail_call: 0,
        is_native: 0,
    };
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct DebugEvent {
    pub event: u32,
    pub source_name: *const u8,
    pub fn_name: *const u8,
    pub line: u32,
    pub frame_depth: u32,
    pub pc_offset: u32,
}

impl DebugEvent {
    pub const EMPTY: Self = Self {
        event: 0,
        source_name: core::ptr::null(),
        fn_name: core::ptr::null(),
        line: 0,
        frame_depth: 0,
        pc_offset: 0,
    };
}

pub type HookFn = unsafe fn(vm: &mut Vm<'_>, event: &DebugEvent, ud: *mut c_void);

#[derive(Debug)]
pub struct FnCounter {
    pub proto: *mut ObjProto,
    pub calls: u64,
    pub inclusive_instructions: u64,
    pub self_instructions: u64,
}

#[derive(Debug)]
pub struct DebugState {
    pub hook_mask: u32,
    pub hook_fn: Option<HookFn>,
    pub hook_ud: *mut c_void,
    pub in_hook: bool,
    pub last_line: u32,
    pub count_interval: u32,
    pub count_remaining: u32,
    pub profiler_enabled: bool,
    pub opcode_counts: [u64; 68],
    pub fn_counters: Vec<FnCounter>,
}

impl DebugState {
    #[must_use]
    pub fn new() -> Self {
        Self {
            hook_mask: 0,
            hook_fn: None,
            hook_ud: null_mut(),
            in_hook: false,
            last_line: 0,
            count_interval: 0,
            count_remaining: 0,
            profiler_enabled: false,
            opcode_counts: [0; 68],
            fn_counters: Vec::new(),
        }
    }

    pub fn set_hook(
        &mut self,
        hook: Option<HookFn>,
        ud: *mut c_void,
        mask: u32,
        count_interval: u32,
    ) {
        self.in_hook = false;
        if hook.is_none() || mask == 0 {
            self.hook_mask = 0;
            self.hook_fn = None;
            self.hook_ud = null_mut();
            self.last_line = 0;
            self.count_interval = 0;
            self.count_remaining = 0;
            return;
        }
        self.hook_fn = hook;
        self.hook_ud = ud;
        self.hook_mask = mask;
        self.last_line = 0;
        let interval = if mask & ELARA_HOOK_COUNT != 0 {
            count_interval.max(1)
        } else {
            count_interval
        };
        self.count_interval = interval;
        self.count_remaining = interval;
    }

    #[must_use]
    pub const fn hooks_enabled(&self) -> bool {
        self.hook_mask != 0
    }

    pub fn set_profiler(&mut self, enabled: bool) {
        self.profiler_enabled = enabled;
        if enabled {
            self.fn_counters.reserve(32);
        }
    }

    fn counter_mut(&mut self, proto: *mut ObjProto) -> &mut FnCounter {
        if let Some(index) = self.fn_counters.iter().position(|c| c.proto == proto) {
            return &mut self.fn_counters[index];
        }
        self.fn_counters.push(FnCounter {
            proto,
            calls: 0,
            inclusive_instructions: 0,
            self_instructions: 0,
        });
        self.fn_counters.last_mut().expect("fn counter")
    }
}

impl Default for DebugState {
    fn default() -> Self {
        Self::new()
    }
}

fn string_pointer(string: *mut ObjString) -> *const u8 {
    if string.is_null() {
        return core::ptr::null();
    }
    // SAFETY: `string` is a live ObjString when non-null.
    let string = unsafe { &*string };
    if string.byte_len == 0 {
        return core::ptr::null();
    }
    string.payload_ptr()
}

fn proto_source_pointer(proto: *mut ObjProto) -> *const u8 {
    if proto.is_null() {
        return core::ptr::null();
    }
    // SAFETY: `proto` is a live ObjProto when non-null.
    unsafe { string_pointer((*proto).source_name) }
}

fn proto_name_pointer(proto: *mut ObjProto) -> *const u8 {
    if proto.is_null() {
        return ANONYMOUS_NAME.as_ptr();
    }
    // SAFETY: `proto` is a live ObjProto when non-null.
    let pointer = unsafe { string_pointer((*proto).name) };
    if pointer.is_null() {
        ANONYMOUS_NAME.as_ptr()
    } else {
        pointer
    }
}

fn native_name_pointer(name: *mut ObjString) -> *const u8 {
    let pointer = string_pointer(name);
    if pointer.is_null() {
        ANONYMOUS_NAME.as_ptr()
    } else {
        pointer
    }
}

impl<'a> Vm<'a> {
    pub fn set_hook(
        &mut self,
        hook: Option<HookFn>,
        ud: *mut c_void,
        mask: u32,
        count_interval: u32,
    ) {
        self.debug.set_hook(hook, ud, mask, count_interval);
    }

    pub fn elara_set_hook(
        &mut self,
        hook: Option<HookFn>,
        ud: *mut c_void,
        mask: u32,
        count_interval: u32,
    ) {
        self.set_hook(hook, ud, mask, count_interval);
    }

    #[must_use]
    pub fn debug_state(&self) -> &DebugState {
        &self.debug
    }

    pub fn debug_state_mut(&mut self) -> &mut DebugState {
        &mut self.debug
    }

    pub(super) fn fire_debug_event(
        &mut self,
        event: u32,
        source_name: *const u8,
        fn_name: *const u8,
        line: u32,
        frame_depth: u32,
        pc_offset: u32,
    ) {
        if event & self.debug.hook_mask == 0 || self.debug.in_hook {
            return;
        }
        let Some(hook) = self.debug.hook_fn else {
            return;
        };
        let ud = self.debug.hook_ud;
        self.debug.in_hook = true;
        let debug_event = DebugEvent {
            event,
            source_name,
            fn_name,
            line,
            frame_depth,
            pc_offset,
        };
        // SAFETY: Host hook is called with a valid event and opaque user data.
        unsafe {
            hook(self, &debug_event, ud);
        }
        self.debug.in_hook = false;
    }

    pub(super) fn fire_call_hook(&mut self, proto: *mut ObjProto) {
        if self.debug.hook_mask & ELARA_HOOK_CALL == 0 {
            return;
        }
        let line = if proto.is_null() {
            0
        } else {
            // SAFETY: `proto` is a live ObjProto.
            unsafe { (*proto).get_line(0) }
        };
        self.fire_debug_event(
            ELARA_HOOK_CALL,
            proto_source_pointer(proto),
            proto_name_pointer(proto),
            line,
            0,
            0,
        );
    }

    pub(super) fn fire_ret_hook(&mut self, proto: *mut ObjProto, line: u32, pc: usize) {
        if self.debug.hook_mask & ELARA_HOOK_RET == 0 {
            return;
        }
        self.fire_debug_event(
            ELARA_HOOK_RET,
            proto_source_pointer(proto),
            proto_name_pointer(proto),
            line,
            0,
            pc as u32,
        );
    }

    pub(super) fn fire_line_hook(&mut self, proto: *mut ObjProto, line: u32, pc: usize) {
        if self.debug.hook_mask & ELARA_HOOK_LINE == 0 || line == 0 {
            return;
        }
        if line == self.debug.last_line {
            return;
        }
        self.debug.last_line = line;
        self.fire_debug_event(
            ELARA_HOOK_LINE,
            proto_source_pointer(proto),
            proto_name_pointer(proto),
            line,
            0,
            pc as u32,
        );
    }

    fn debug_frame_at(&self, depth: u32) -> Option<&super::runtime::ActiveFrame> {
        let depth = depth as usize;
        if depth >= self.frames.len() {
            return None;
        }
        Some(&self.frames[self.frames.len() - 1 - depth])
    }

    #[must_use]
    pub fn debug_get_frame(&self, depth: u32) -> Option<FrameInfo> {
        let frame = self.debug_frame_at(depth)?;
        // SAFETY: Active frames own a live closure and prototype.
        let proto = unsafe { (*frame.closure).proto };
        if proto.is_null() {
            return None;
        }
        // SAFETY: `proto` is a live ObjProto.
        let (num_params, max_stack) =
            unsafe { ((*proto).num_params as u16, (*proto).max_stack_size as u16) };
        let line = unsafe { (*proto).get_line(frame.pc as u32) };
        Some(FrameInfo {
            source_name: proto_source_pointer(proto),
            line,
            num_params,
            num_locals: max_stack,
            is_tail_call: u8::from(frame.is_tail_call),
            is_native: 0,
        })
    }

    /// # Safety
    /// `out_info` must be null or point to writable `FrameInfo` storage.
    pub unsafe fn elara_debug_get_frame(&self, depth: u32, out_info: *mut FrameInfo) -> bool {
        if out_info.is_null() {
            return false;
        }
        let Some(info) = self.debug_get_frame(depth) else {
            return false;
        };
        // SAFETY: `out_info` is non-null and points to writable storage.
        unsafe {
            out_info.write(info);
        }
        true
    }

    #[must_use]
    pub fn debug_get_local(&self, depth: u32, reg_idx: u16) -> Option<Value> {
        let frame = self.debug_frame_at(depth)?;
        if frame.closure.is_null() {
            return None;
        }
        // SAFETY: The frame owns a live closure and prototype.
        let proto = unsafe { (*frame.closure).proto };
        if proto.is_null() {
            return None;
        }
        // SAFETY: `proto` is a live ObjProto.
        let max_stack = unsafe { (*proto).max_stack_size as usize };
        let index = reg_idx as usize;
        if index >= max_stack || index >= frame.reg_count || frame.regs.is_null() {
            return None;
        }
        // SAFETY: `index < reg_count` and `regs` owns that many live register slots.
        Some(unsafe { *frame.regs.add(index) })
    }

    /// # Safety
    /// `out_val` must be null or point to writable `Value` storage.
    pub unsafe fn elara_debug_get_local(
        &self,
        depth: u32,
        reg_idx: u16,
        out_val: *mut Value,
    ) -> bool {
        if out_val.is_null() {
            return false;
        }
        let Some(value) = self.debug_get_local(depth, reg_idx) else {
            return false;
        };
        // SAFETY: `out_val` is non-null and points to writable storage.
        unsafe {
            out_val.write(value);
        }
        true
    }

    pub fn debug_set_local(&mut self, depth: u32, reg_idx: u16, value: Value) -> bool {
        let len = self.frames.len();
        let depth = depth as usize;
        if depth >= len {
            return false;
        }
        let frame = &mut self.frames[len - 1 - depth];
        if frame.closure.is_null() {
            return false;
        }
        // SAFETY: The frame owns a live closure and prototype.
        let proto = unsafe { (*frame.closure).proto };
        if proto.is_null() {
            return false;
        }
        // SAFETY: `proto` is a live ObjProto.
        let max_stack = unsafe { (*proto).max_stack_size as usize };
        let index = reg_idx as usize;
        if index >= max_stack || index >= frame.reg_count || frame.regs.is_null() {
            return false;
        }
        // SAFETY: `index < reg_count` and `regs` owns that many live register slots.
        unsafe {
            *frame.regs.add(index) = value;
        }
        true
    }

    pub fn elara_debug_set_local(&mut self, depth: u32, reg_idx: u16, value: Value) -> bool {
        self.debug_set_local(depth, reg_idx, value)
    }

    pub fn set_profiler(&mut self, enabled: bool) {
        self.debug.set_profiler(enabled);
    }

    pub fn elara_set_profiler(&mut self, enabled: bool) {
        self.set_profiler(enabled);
    }

    pub(super) fn profile_call(&mut self, proto: *mut ObjProto) {
        if !self.debug.profiler_enabled || proto.is_null() {
            return;
        }
        self.debug.counter_mut(proto).calls = self.debug.counter_mut(proto).calls.saturating_add(1);
    }

    pub(super) fn profile_instruction(&mut self, opcode: u8) {
        if !self.debug.profiler_enabled {
            return;
        }
        let slot = usize::from(opcode);
        if let Some(count) = self.debug.opcode_counts.get_mut(slot) {
            *count = count.saturating_add(1);
        }
        let frame_count = self.frames.len();
        for index in 0..frame_count {
            let closure = self.frames[index].closure;
            if closure.is_null() {
                continue;
            }
            // SAFETY: Active frames own a live closure and prototype.
            let proto = unsafe { (*closure).proto };
            if proto.is_null() {
                continue;
            }
            let counter = self.debug.counter_mut(proto);
            counter.inclusive_instructions = counter.inclusive_instructions.saturating_add(1);
        }
        if let Some(frame) = self.frames.last()
            && !frame.closure.is_null()
        {
            // SAFETY: The frame owns a live closure and prototype.
            let proto = unsafe { (*frame.closure).proto };
            if !proto.is_null() {
                let counter = self.debug.counter_mut(proto);
                counter.self_instructions = counter.self_instructions.saturating_add(1);
            }
        }
    }

    pub(super) fn fire_count_hook(&mut self, proto: *mut ObjProto, line: u32, pc: usize) {
        if self.debug.hook_mask & ELARA_HOOK_COUNT == 0 || self.debug.in_hook {
            return;
        }
        if self.debug.count_interval == 0 {
            self.debug.count_interval = 1;
        }
        if self.debug.count_remaining == 0 {
            self.debug.count_remaining = self.debug.count_interval;
        }
        self.debug.count_remaining -= 1;
        if self.debug.count_remaining == 0 {
            self.debug.count_remaining = self.debug.count_interval;
            self.fire_debug_event(
                ELARA_HOOK_COUNT,
                proto_source_pointer(proto),
                proto_name_pointer(proto),
                line,
                0,
                pc as u32,
            );
        }
    }

    pub(super) fn fire_native_call_hook(&mut self, name: *mut ObjString) {
        if self.debug.hook_mask & ELARA_HOOK_CALL == 0 {
            return;
        }
        self.fire_debug_event(
            ELARA_HOOK_CALL,
            core::ptr::null(),
            native_name_pointer(name),
            0,
            0,
            0,
        );
    }

    pub(super) fn fire_native_ret_hook(&mut self, name: *mut ObjString) {
        if self.debug.hook_mask & ELARA_HOOK_RET == 0 {
            return;
        }
        self.fire_debug_event(
            ELARA_HOOK_RET,
            core::ptr::null(),
            native_name_pointer(name),
            0,
            0,
            0,
        );
    }
}

fn proto_string_value(proto: *mut ObjProto) -> String {
    if proto.is_null() {
        return String::new();
    }
    // SAFETY: `proto` is a live ObjProto.
    let source = unsafe { (*proto).source_name };
    if source.is_null() {
        return String::new();
    }
    // SAFETY: `source` is a live ObjString.
    unsafe { String::from_utf8_lossy((*source).as_bytes()).into_owned() }
}

fn proto_name_string(proto: *mut ObjProto) -> String {
    if proto.is_null() {
        return "<anonymous>".to_string();
    }
    // SAFETY: `proto` is a live ObjProto.
    let name = unsafe { (*proto).name };
    if name.is_null() {
        return "<anonymous>".to_string();
    }
    // SAFETY: `name` is a live ObjString.
    let bytes = unsafe { (*name).as_bytes() };
    if bytes.is_empty() {
        "<anonymous>".to_string()
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

fn json_escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len() + 2);
    escaped.push('"');
    for byte in text.chars() {
        match byte {
            '"' => escaped.push_str("\\\""),
            '\\' => escaped.push_str("\\\\"),
            ch if (ch as u32) < 0x20 => {
                let _ = write!(escaped, "\\u{:04x}", ch as u32);
            }
            ch => escaped.push(ch),
        }
    }
    escaped.push('"');
    escaped
}

fn value_tostring(value: Value) -> String {
    if value.is_nil() {
        return "nil".to_string();
    }
    if value.is_bool() {
        return if value.as_bool() { "true" } else { "false" }.to_string();
    }
    if let Some(integer) = value.to_i64() {
        return integer.to_string();
    }
    if value.is_float() {
        let float = value.as_f64();
        return if float.is_nan() {
            "nan".to_string()
        } else if float == f64::INFINITY {
            "inf".to_string()
        } else if float == f64::NEG_INFINITY {
            "-inf".to_string()
        } else {
            float.to_string()
        };
    }
    if value.is_obj_type(ObjType::String) {
        // SAFETY: The value tag was verified as ObjType::String.
        let bytes = unsafe { (*value.as_obj().cast::<ObjString>()).as_bytes() };
        return String::from_utf8_lossy(bytes).into_owned();
    }
    if value.is_lightud() || value.is_obj_type(ObjType::Userdata) {
        return "<userdata>".to_string();
    }
    match value.obj_type() {
        Some(ObjType::Tuple) => "<tuple>".to_string(),
        Some(ObjType::Array) => "<array>".to_string(),
        Some(ObjType::Table) => "<table>".to_string(),
        Some(ObjType::Closure | ObjType::NativeFn) => "<function>".to_string(),
        Some(ObjType::Fiber) => "<fiber>".to_string(),
        Some(ObjType::Struct) => match value_struct_name(value) {
            Some(name) => format!("<struct {name}>"),
            None => "<struct>".to_string(),
        },
        Some(ObjType::Enum) => match value_enum_name(value) {
            Some(name) => format!("<enum {name}>"),
            None => "<enum>".to_string(),
        },
        _ => "<userdata>".to_string(),
    }
}

#[must_use]
pub fn format_dap_stack_trace(vm: &Vm<'_>) -> String {
    let depth = vm.frames.len();
    let mut output = String::from("{\"stackFrames\":[");
    for index in 0..depth {
        let frame_depth = index as u32;
        let Some(frame) = vm.debug_frame_at(frame_depth) else {
            continue;
        };
        if index > 0 {
            output.push(',');
        }
        let proto = if frame.closure.is_null() {
            null_mut()
        } else {
            // SAFETY: The frame owns a live closure.
            unsafe { (*frame.closure).proto }
        };
        let line = if proto.is_null() {
            0
        } else {
            // SAFETY: `proto` is a live ObjProto.
            unsafe { (*proto).get_line(frame.pc as u32) }
        };
        let name = json_escape(&proto_name_string(proto));
        let source = json_escape(&proto_string_value(proto));
        let _ = write!(
            output,
            "{{\"id\":{frame_depth},\"name\":{name},\"source\":{{\"name\":{source},\"path\":{source}}},\"line\":{line},\"column\":0,\"pc\":{}}}",
            frame.pc
        );
    }
    output.push_str("],\"scopes\":[");
    for index in 0..depth {
        let frame_depth = index as u32;
        if index > 0 {
            output.push(',');
        }
        let locals_count = vm
            .debug_get_frame(frame_depth)
            .map(|info| info.num_locals)
            .unwrap_or(0);
        output.push_str("{\"frameId\":");
        let _ = write!(output, "{frame_depth}");
        output.push_str(",\"locals\":[");
        for register in 0..locals_count {
            if register > 0 {
                output.push(',');
            }
            let value = vm
                .debug_get_local(frame_depth, register)
                .unwrap_or(Value::NIL);
            let rendered = json_escape(&value_tostring(value));
            let ty = json_escape(&value_type_name(value));
            let _ = write!(
                output,
                "{{\"name\":\"R{register}\",\"value\":{rendered},\"type\":{ty}}}"
            );
        }
        output.push_str("]}");
    }
    output.push_str("]}");
    output
}
