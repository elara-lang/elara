use core::ffi::c_void;
use core::ptr::null_mut;

use crate::compiler::ObjProto;
use crate::value::ObjString;

use super::runtime::Vm;

pub const ELARA_HOOK_CALL: u32 = 1 << 0;
pub const ELARA_HOOK_RET: u32 = 1 << 1;
pub const ELARA_HOOK_LINE: u32 = 1 << 2;
pub const ELARA_HOOK_COUNT: u32 = 1 << 3;

const ANONYMOUS_NAME: &[u8] = b"<anonymous>\0";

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
