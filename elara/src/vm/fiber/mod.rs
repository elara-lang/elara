mod runtime;

use core::fmt;
use core::mem::size_of;
use core::ptr::{NonNull, null_mut};

pub use runtime::{
    FiberContext, FiberInvoker, FiberResume, FiberRuntime, FiberStep, FiberStepInvoker,
};

use crate::compiler::{Instruction, ObjProto};
use crate::gc::{GcAllocator, gc_barrier_forward};
use crate::status::ElaraStatus;
use crate::value::{GcHeader, ObjType, Value};

use super::runtime::ObjClosure;
use super::upvalue::ObjUpvalue;

pub const ELARA_MIN_STACK_SLOTS: usize = 64;
pub const ELARA_MAX_STACK_SLOTS: usize = 65536;
pub const ELARA_MAX_CALL_DEPTH: usize = 1024;
pub const ELARA_INITIAL_FRAME_CAPACITY: usize = 8;

pub const FRAME_FLAG_PCALL: u8 = 1 << 0;
pub const FRAME_FLAG_C_BOUNDARY: u8 = 1 << 1;
pub const FRAME_FLAG_METHOD: u8 = 1 << 2;

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FiberStatus {
    Suspended = 0,
    Running = 1,
    Normal = 2,
    Dead = 3,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CallFrame {
    pub closure: *mut ObjClosure,
    pub pc: *const Instruction,
    pub base_idx: u32,
    pub func_idx: u32,
    pub num_results: u16,
    pub vararg_count: u16,
    pub flags: u8,
    pub reserved: [u8; 3],
}

impl CallFrame {
    pub const EMPTY: Self = Self {
        closure: core::ptr::null_mut(),
        pc: core::ptr::null(),
        base_idx: 0,
        func_idx: 0,
        num_results: 0,
        vararg_count: 0,
        flags: 0,
        reserved: [0; 3],
    };

    #[must_use]
    pub fn fixed_call(
        func_idx: u32,
        closure: *mut ObjClosure,
        pc: *const Instruction,
        num_results: u16,
    ) -> Self {
        Self {
            closure,
            pc,
            base_idx: func_idx.saturating_add(1),
            func_idx,
            num_results,
            vararg_count: 0,
            flags: 0,
            reserved: [0; 3],
        }
    }

    pub fn variadic_call(
        func_idx: u32,
        num_args: u16,
        num_params: u16,
        closure: *mut ObjClosure,
        pc: *const Instruction,
        num_results: u16,
    ) -> Result<Self, FiberError> {
        if num_args < num_params {
            return Err(FiberError::runtime(format!(
                "Wrong number of arguments: expected at least {num_params}, got {num_args}"
            )));
        }
        Ok(Self {
            closure,
            pc,
            base_idx: func_idx.saturating_add(1),
            func_idx,
            num_results,
            vararg_count: num_args - num_params,
            flags: 0,
            reserved: [0; 3],
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FiberError {
    pub status: ElaraStatus,
    pub message: String,
    pub payload: Value,
}

impl FiberError {
    fn runtime(message: impl Into<String>) -> Self {
        Self {
            status: ElaraStatus::ErrRuntime,
            message: message.into(),
            payload: Value::NIL,
        }
    }

    fn overflow() -> Self {
        Self::runtime("Fiber stack overflow")
    }

    fn oom() -> Self {
        Self {
            status: ElaraStatus::ErrOom,
            message: "Out of memory".to_string(),
            payload: Value::NIL,
        }
    }
}

impl fmt::Display for FiberError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for FiberError {}

#[repr(C, align(8))]
pub struct ObjFiber {
    pub header: GcHeader,
    pub stack: *mut Value,
    pub stack_capacity: u32,
    pub stack_top: u32,
    pub open_top: u32,
    pub frames: *mut CallFrame,
    pub frame_count: u16,
    pub frame_capacity: u16,
    pub open_upvalues: *mut ObjUpvalue,
    pub caller: *mut ObjFiber,
    pub status: FiberStatus,
    pub resume_value: Value,
    pub resume_has_value: u8,
    pub reserved: [u8; 7],
    pub gclist: *mut GcHeader,
}

impl ObjFiber {
    pub fn new(
        alloc: &mut GcAllocator,
        all_objects: &mut *mut GcHeader,
        gc_color: u8,
    ) -> Option<NonNull<Self>> {
        let stack_capacity = ELARA_MIN_STACK_SLOTS;
        let frame_capacity = ELARA_INITIAL_FRAME_CAPACITY;
        let stack_bytes = stack_capacity.checked_mul(size_of::<Value>())?;
        let frame_bytes = frame_capacity.checked_mul(size_of::<CallFrame>())?;

        let stack_raw = alloc.alloc_bytes(stack_bytes)?;
        let stack = stack_raw.as_ptr().cast::<Value>();
        // SAFETY: `stack` has `stack_capacity` Value slots allocated above.
        unsafe {
            for index in 0..stack_capacity {
                stack.add(index).write(Value::NIL);
            }
        }

        let Some(frame_raw) = alloc.alloc_bytes(frame_bytes) else {
            // SAFETY: `stack` was allocated with `stack_bytes` above.
            unsafe { alloc.free_bytes(stack.cast::<u8>(), stack_bytes) };
            return None;
        };
        let frames = frame_raw.as_ptr().cast::<CallFrame>();
        // SAFETY: `frames` has `frame_capacity` CallFrame slots allocated above.
        unsafe {
            for index in 0..frame_capacity {
                frames.add(index).write(CallFrame::EMPTY);
            }
        }

        let Some(raw) = alloc.alloc_bytes(size_of::<Self>()) else {
            // SAFETY: `frames` and `stack` were allocated with their sizes above.
            unsafe {
                alloc.free_bytes(frames.cast::<u8>(), frame_bytes);
                alloc.free_bytes(stack.cast::<u8>(), stack_bytes);
            }
            return None;
        };
        let pointer = raw.as_ptr().cast::<Self>();
        // SAFETY: `raw` is an aligned allocation of `size_of::<Self>()` bytes;
        // linking it prepends a freshly initialized object to `all_objects`.
        unsafe {
            pointer.write(Self {
                header: GcHeader::new(ObjType::Fiber, gc_color),
                stack,
                stack_capacity: stack_capacity as u32,
                stack_top: 0,
                open_top: 0,
                frames,
                frame_count: 0,
                frame_capacity: frame_capacity as u16,
                open_upvalues: core::ptr::null_mut(),
                caller: core::ptr::null_mut(),
                status: FiberStatus::Suspended,
                resume_value: Value::NIL,
                resume_has_value: 0,
                reserved: [0; 7],
                gclist: core::ptr::null_mut(),
            });
            (*pointer).header.next = *all_objects;
            *all_objects = pointer.cast::<GcHeader>();
            Some(NonNull::new_unchecked(pointer))
        }
    }

    pub fn ensure_stack(
        &mut self,
        needed_slots: usize,
        alloc: &mut GcAllocator,
    ) -> Result<(), FiberError> {
        if needed_slots > ELARA_MAX_STACK_SLOTS {
            return Err(FiberError::overflow());
        }
        let needed = needed_slots.max(ELARA_MIN_STACK_SLOTS);
        if needed <= self.stack_capacity as usize {
            return Ok(());
        }
        let new_capacity = needed.next_power_of_two();
        if new_capacity > ELARA_MAX_STACK_SLOTS {
            return Err(FiberError::overflow());
        }
        let old_capacity = self.stack_capacity as usize;
        let old_bytes = old_capacity
            .checked_mul(size_of::<Value>())
            .ok_or_else(FiberError::overflow)?;
        let new_bytes = new_capacity
            .checked_mul(size_of::<Value>())
            .ok_or_else(FiberError::overflow)?;
        // SAFETY: `self.stack` was allocated by `alloc` with `old_bytes`.
        let Some(raw) =
            (unsafe { alloc.realloc_bytes(self.stack.cast::<u8>(), old_bytes, new_bytes) })
        else {
            return Err(FiberError::oom());
        };
        let new_stack = raw.as_ptr().cast::<Value>();
        // SAFETY: `new_stack` owns `new_capacity` slots; the tail is uninitialized.
        unsafe {
            for index in old_capacity..new_capacity {
                new_stack.add(index).write(Value::NIL);
            }
        }
        self.stack = new_stack;
        self.stack_capacity = u32::try_from(new_capacity).map_err(|_| FiberError::overflow())?;
        self.rebase_upvalues(new_stack);
        Ok(())
    }

    pub fn ensure_frames(
        &mut self,
        needed_frames: usize,
        alloc: &mut GcAllocator,
    ) -> Result<(), FiberError> {
        if needed_frames > ELARA_MAX_CALL_DEPTH {
            return Err(FiberError::overflow());
        }
        let needed = needed_frames.max(ELARA_INITIAL_FRAME_CAPACITY);
        if needed <= self.frame_capacity as usize {
            return Ok(());
        }
        let new_capacity = needed.next_power_of_two();
        if new_capacity > ELARA_MAX_CALL_DEPTH {
            return Err(FiberError::overflow());
        }
        let old_capacity = self.frame_capacity as usize;
        let old_bytes = old_capacity
            .checked_mul(size_of::<CallFrame>())
            .ok_or_else(FiberError::overflow)?;
        let new_bytes = new_capacity
            .checked_mul(size_of::<CallFrame>())
            .ok_or_else(FiberError::overflow)?;
        // SAFETY: `self.frames` was allocated by `alloc` with `old_bytes`.
        let Some(raw) =
            (unsafe { alloc.realloc_bytes(self.frames.cast::<u8>(), old_bytes, new_bytes) })
        else {
            return Err(FiberError::oom());
        };
        let new_frames = raw.as_ptr().cast::<CallFrame>();
        // SAFETY: `new_frames` owns `new_capacity` slots; the tail is uninitialized.
        unsafe {
            for index in old_capacity..new_capacity {
                new_frames.add(index).write(CallFrame::EMPTY);
            }
        }
        self.frames = new_frames;
        self.frame_capacity = u16::try_from(new_capacity).map_err(|_| FiberError::overflow())?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push_fixed_call(
        &mut self,
        func_idx: u32,
        num_args: u16,
        num_params: u16,
        max_stack: u16,
        closure: *mut ObjClosure,
        pc: *const Instruction,
        num_results: u16,
        alloc: &mut GcAllocator,
    ) -> Result<CallFrame, FiberError> {
        if num_args != num_params {
            return Err(FiberError::runtime(format!(
                "Wrong number of arguments: expected {num_params}, got {num_args}"
            )));
        }
        self.push_call_window(
            func_idx,
            num_args,
            max_stack,
            closure,
            pc,
            num_results,
            0,
            alloc,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push_variadic_call(
        &mut self,
        func_idx: u32,
        num_args: u16,
        num_params: u16,
        max_stack: u16,
        closure: *mut ObjClosure,
        pc: *const Instruction,
        num_results: u16,
        alloc: &mut GcAllocator,
    ) -> Result<CallFrame, FiberError> {
        if num_args < num_params {
            return Err(FiberError::runtime(format!(
                "Wrong number of arguments: expected at least {num_params}, got {num_args}"
            )));
        }
        self.push_call_window(
            func_idx,
            num_args,
            max_stack,
            closure,
            pc,
            num_results,
            num_args - num_params,
            alloc,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn push_call_window(
        &mut self,
        func_idx: u32,
        num_args: u16,
        max_stack: u16,
        closure: *mut ObjClosure,
        pc: *const Instruction,
        num_results: u16,
        vararg_count: u16,
        alloc: &mut GcAllocator,
    ) -> Result<CallFrame, FiberError> {
        let base_idx = func_idx.checked_add(1).ok_or_else(FiberError::overflow)?;
        let register_slots = usize::from(max_stack.max(num_args));
        let needed = (base_idx as usize)
            .checked_add(register_slots)
            .ok_or_else(FiberError::overflow)?;
        self.ensure_stack(needed, alloc)?;
        let frame = CallFrame {
            closure,
            pc,
            base_idx,
            func_idx,
            num_results,
            vararg_count,
            flags: 0,
            reserved: [0; 3],
        };
        self.push_frame(frame, alloc)?;
        Ok(frame)
    }

    #[must_use]
    pub fn frame_base_ptr(&self, frame_index: usize) -> Option<*mut Value> {
        if self.stack.is_null() || self.frames.is_null() || frame_index >= self.frame_count as usize
        {
            return None;
        }
        // SAFETY: `frame_index < frame_count` and frames owns initialized slots.
        let frame = unsafe { &*self.frames.add(frame_index) };
        if frame.base_idx >= self.stack_capacity {
            return None;
        }
        // SAFETY: `base_idx < stack_capacity` and stack owns that many slots.
        Some(unsafe { self.stack.add(frame.base_idx as usize) })
    }

    pub fn push_frame(
        &mut self,
        frame: CallFrame,
        alloc: &mut GcAllocator,
    ) -> Result<(), FiberError> {
        let needed = self.frame_count as usize + 1;
        if needed > ELARA_MAX_CALL_DEPTH {
            return Err(FiberError::overflow());
        }
        self.ensure_frames(needed, alloc)?;
        let slot = self.frame_count as usize;
        // SAFETY: `ensure_frames` guarantees `slot < frame_capacity`.
        unsafe {
            self.frames.add(slot).write(frame);
        }
        self.frame_count += 1;
        Ok(())
    }

    pub fn pop_frame(&mut self) -> Option<CallFrame> {
        if self.frame_count == 0 {
            return None;
        }
        self.frame_count -= 1;
        let slot = self.frame_count as usize;
        // SAFETY: `slot < frame_capacity` and holds an initialized CallFrame.
        let frame = unsafe { self.frames.add(slot).read() };
        // SAFETY: `slot < frame_capacity`; reset the popped slot.
        unsafe {
            self.frames.add(slot).write(CallFrame::EMPTY);
        }
        Some(frame)
    }

    #[must_use]
    pub fn has_c_boundary(&self) -> bool {
        if self.frame_count == 0 || self.frames.is_null() {
            return false;
        }
        for index in 0..self.frame_count as usize {
            // SAFETY: `index < frame_count` and `frames` owns `frame_capacity`
            // initialized CallFrame slots.
            let frame = unsafe { &*self.frames.add(index) };
            if frame.flags & FRAME_FLAG_C_BOUNDARY != 0 {
                return true;
            }
        }
        false
    }

    pub fn close_upvalues_from(&mut self, min_stack_idx: u32) {
        while !self.open_upvalues.is_null()
            && unsafe { (*self.open_upvalues).stack_idx } >= min_stack_idx
        {
            let upval = self.open_upvalues;
            // SAFETY: `upval` is the live head of the sorted open list, and its
            // `location` points into this fiber's live stack slot.
            let value = unsafe {
                let upvalue = &mut *upval;
                self.open_upvalues = upvalue.next_open;
                let value = *upvalue.location;
                upvalue.closed = value;
                upvalue.location = &raw mut upvalue.closed;
                upvalue.next_open = core::ptr::null_mut();
                upvalue.stack_idx = ObjUpvalue::CLOSED_STACK_IDX;
                value
            };
            // SAFETY: `upval` is a live closed upvalue.
            unsafe {
                gc_barrier_forward(upval.cast::<GcHeader>(), value);
            }
        }
    }

    pub fn close_upvalues(&mut self) {
        self.close_upvalues_from(0);
    }

    pub fn capture_upvalue(
        &mut self,
        stack_idx: u32,
        alloc: &mut GcAllocator,
        all_objects: &mut *mut GcHeader,
        gc_color: u8,
    ) -> Result<*mut ObjUpvalue, FiberError> {
        if stack_idx >= self.stack_capacity || self.stack.is_null() {
            return Err(FiberError::runtime("Upvalue stack index out of bounds"));
        }
        let mut previous: *mut ObjUpvalue = null_mut();
        let mut current = self.open_upvalues;
        while !current.is_null() {
            // SAFETY: Every node in `open_upvalues` is a live ObjUpvalue.
            let current_idx = unsafe { (*current).stack_idx };
            if current_idx <= stack_idx {
                break;
            }
            previous = current;
            // SAFETY: `current` is a live ObjUpvalue node.
            current = unsafe { (*current).next_open };
        }
        if !current.is_null() && unsafe { (*current).stack_idx } == stack_idx {
            return Ok(current);
        }
        let Some(raw) = alloc.alloc_bytes(size_of::<ObjUpvalue>()) else {
            return Err(FiberError::oom());
        };
        let pointer = raw.as_ptr().cast::<ObjUpvalue>();
        // SAFETY: `raw` is an aligned allocation of `size_of::<ObjUpvalue>()`.
        unsafe {
            pointer.write(ObjUpvalue {
                header: GcHeader::new(ObjType::Upvalue, gc_color),
                location: self.stack.add(stack_idx as usize),
                closed: Value::NIL,
                next_open: current,
                stack_idx,
                reserved: 0,
            });
            (*pointer).header.next = *all_objects;
            *all_objects = pointer.cast::<GcHeader>();
            if previous.is_null() {
                self.open_upvalues = pointer;
            } else {
                (*previous).next_open = pointer;
            }
        }
        Ok(pointer)
    }

    /// # Safety
    /// `proto` must be a live prototype; `parent` must be null or point to a
    /// live closure with enough upvalues for inherited descriptors.
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn capture_closure(
        &mut self,
        proto: *mut ObjProto,
        parent: *mut ObjClosure,
        frame_base_idx: u32,
        alloc: &mut GcAllocator,
        all_objects: &mut *mut GcHeader,
        gc_color: u8,
    ) -> Result<*mut ObjClosure, FiberError> {
        // SAFETY: Callers pass a live ObjProto pointer.
        let count = unsafe { (*proto).upvalue_count as usize };
        // SAFETY: `proto` is a live ObjProto supplied by the caller.
        let Some(closure) = (unsafe { ObjClosure::allocate(alloc, all_objects, gc_color, proto) })
        else {
            return Err(FiberError::oom());
        };
        for index in 0..count {
            // SAFETY: `index < upvalue_count`.
            let descriptor = unsafe { *(*proto).upvalues.add(index) };
            let upvalue = if descriptor.is_local != 0 {
                let target_idx = frame_base_idx
                    .checked_add(u32::from(descriptor.index))
                    .ok_or_else(FiberError::overflow)?;
                self.capture_upvalue(target_idx, alloc, all_objects, gc_color)?
            } else {
                if parent.is_null() {
                    return Err(FiberError::runtime("Parent closure is null"));
                }
                // SAFETY: `parent` is a live ObjClosure.
                let parent_count = unsafe { (*parent).upvalue_count };
                if descriptor.index >= parent_count {
                    return Err(FiberError::runtime("Parent upvalue index out of bounds"));
                }
                // SAFETY: `upvalues` owns `parent_count` pointers.
                unsafe { *(*parent).upvalues.add(descriptor.index as usize) }
            };
            // SAFETY: `closure` owns `count` upvalue pointer slots.
            unsafe { *(*closure).upvalues.add(index) = upvalue };
        }
        Ok(closure)
    }

    fn rebase_upvalues(&mut self, new_stack: *mut Value) {
        let mut current = self.open_upvalues;
        while !current.is_null() {
            // SAFETY: Every node in `open_upvalues` is a live ObjUpvalue
            // linked by `next_open`.
            let next = unsafe { (*current).next_open };
            let stack_idx = unsafe { (*current).stack_idx };
            if stack_idx != ObjUpvalue::CLOSED_STACK_IDX {
                // SAFETY: `new_stack` owns at least `stack_idx + 1` slots.
                unsafe {
                    (*current).location = new_stack.add(stack_idx as usize);
                }
            }
            current = next;
        }
    }
}
