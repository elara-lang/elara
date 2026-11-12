use core::ptr::{NonNull, null, null_mut};

use crate::gc::{GC_FIXED, GcAllocator};
use crate::status::ElaraStatus;
use crate::value::{GcHeader, InternPool, ObjString, ObjType, Value};

pub const ELARA_MAX_TRACE_FRAMES: usize = 64;

#[must_use]
pub const fn is_catchable_status(status: ElaraStatus) -> bool {
    matches!(
        status,
        ElaraStatus::ErrRuntime
            | ElaraStatus::ErrModule
            | ElaraStatus::ErrSyntax
            | ElaraStatus::ErrVerify
            | ElaraStatus::ErrType
    )
}

#[must_use]
pub const fn skips_defer_hooks(status: ElaraStatus) -> bool {
    matches!(status, ElaraStatus::ErrGas | ElaraStatus::ErrOom)
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct TraceEntry {
    pub source_name: *mut ObjString,
    pub fn_name: *const u8,
    pub fn_name_len: u16,
    pub is_native: u8,
    pub omitted_tail_calls: u8,
    pub line: u32,
    pub pc: u32,
}

impl TraceEntry {
    pub const EMPTY: Self = Self {
        source_name: null_mut(),
        fn_name: null(),
        fn_name_len: 0,
        is_native: 0,
        omitted_tail_calls: 0,
        line: 0,
        pc: 0,
    };
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RaisedError {
    pub status: ElaraStatus,
    pub message: String,
    pub payload: Value,
}

impl RaisedError {
    #[must_use]
    pub fn runtime(message: impl Into<String>, payload: Value) -> Self {
        Self {
            status: ElaraStatus::ErrRuntime,
            message: message.into(),
            payload,
        }
    }

    #[must_use]
    pub fn payload(payload: Value) -> Self {
        Self::runtime("", payload)
    }

    #[must_use]
    pub fn at(status: ElaraStatus, message: impl Into<String>, payload: Value) -> Self {
        Self {
            status,
            message: message.into(),
            payload,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CapturedTraceFrame {
    pub source_name: *mut ObjString,
    pub fn_name: Vec<u8>,
    pub is_native: bool,
    pub omitted_tail_calls: u8,
    pub line: u32,
    pub pc: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct ErrorFrame<'a> {
    pub source_name: *mut ObjString,
    pub fn_name: &'a [u8],
    pub is_native: bool,
    pub omitted_tail_calls: u8,
    pub line: u32,
    pub pc: u32,
}

impl<'a> ErrorFrame<'a> {
    #[must_use]
    pub fn new(source_name: *mut ObjString, fn_name: &'a [u8], line: u32, pc: u32) -> Self {
        Self {
            source_name,
            fn_name,
            is_native: false,
            omitted_tail_calls: 0,
            line,
            pc,
        }
    }

    #[must_use]
    pub fn native(source_name: *mut ObjString, fn_name: &'a [u8], omitted_tail_calls: u8) -> Self {
        Self {
            source_name,
            fn_name,
            is_native: true,
            omitted_tail_calls,
            line: 0,
            pc: 0,
        }
    }

    #[must_use]
    pub fn with_tail_calls(mut self, omitted_tail_calls: u8) -> Self {
        self.omitted_tail_calls = omitted_tail_calls;
        self
    }
}

pub struct ErrorState {
    pub oom_string: *mut ObjString,
    pub trace_frames: [TraceEntry; ELARA_MAX_TRACE_FRAMES],
    pub trace_count: usize,
    pub last_status: ElaraStatus,
    pub last_message: Value,
    pub last_error: *mut ObjString,
}

impl ErrorState {
    pub fn new(
        alloc: &mut GcAllocator,
        all_objects: &mut *mut GcHeader,
        pool: &mut InternPool,
    ) -> Option<Self> {
        let oom_string = pool.intern_always(alloc, all_objects, GC_FIXED, b"Out of memory")?;
        Some(Self {
            oom_string: oom_string.as_ptr(),
            trace_frames: [TraceEntry::EMPTY; ELARA_MAX_TRACE_FRAMES],
            trace_count: 0,
            last_status: ElaraStatus::Ok,
            last_message: Value::NIL,
            last_error: null_mut(),
        })
    }

    pub fn capture_trace(&mut self, frames: &[ErrorFrame<'_>]) {
        let count = frames.len().min(ELARA_MAX_TRACE_FRAMES);
        self.trace_count = count;
        for (slot, frame) in self
            .trace_frames
            .iter_mut()
            .zip(frames.iter().rev().take(count))
        {
            *slot = TraceEntry {
                source_name: frame.source_name,
                fn_name: frame.fn_name.as_ptr(),
                fn_name_len: u16::try_from(frame.fn_name.len()).unwrap_or(u16::MAX),
                is_native: u8::from(frame.is_native),
                omitted_tail_calls: frame.omitted_tail_calls,
                line: if frame.is_native { 0 } else { frame.line },
                pc: frame.pc,
            };
        }
        for slot in self.trace_frames.iter_mut().skip(count) {
            *slot = TraceEntry::EMPTY;
        }
    }

    pub fn record_error(&mut self, status: ElaraStatus, message: Value, frames: &[ErrorFrame<'_>]) {
        self.last_status = status;
        self.last_message = message;
        self.last_error = if message.is_obj_type(ObjType::String) {
            message.as_obj().cast::<ObjString>()
        } else {
            null_mut()
        };
        self.capture_trace(frames);
    }

    pub fn record_oom(&mut self, frames: &[ErrorFrame<'_>]) {
        let message = self.out_of_memory_value();
        self.record_error(ElaraStatus::ErrOom, message, frames);
    }

    pub fn record_raised(&mut self, error: RaisedError, frames: &[ErrorFrame<'_>]) {
        self.record_error(error.status, error.payload, frames);
    }

    #[must_use]
    pub fn out_of_memory_value(&self) -> Value {
        let Some(pointer) = NonNull::new(self.oom_string.cast::<GcHeader>()) else {
            return Value::NIL;
        };
        Value::from_obj(pointer, ObjType::String)
    }

    #[must_use]
    pub fn trace(&self) -> &[TraceEntry] {
        &self.trace_frames[..self.trace_count]
    }

    #[must_use]
    pub fn trace_count(&self) -> usize {
        self.trace_count
    }

    #[must_use]
    pub fn last_status(&self) -> ElaraStatus {
        self.last_status
    }

    #[must_use]
    pub fn last_message(&self) -> Value {
        self.last_message
    }

    #[must_use]
    pub fn last_error(&self) -> *mut ObjString {
        self.last_error
    }

    #[must_use]
    pub fn oom_string(&self) -> *mut ObjString {
        self.oom_string
    }
}
