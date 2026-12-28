use core::fmt;

use crate::status::ElaraStatus;
use crate::value::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TailCallError {
    pub status: ElaraStatus,
    pub message: String,
}

impl TailCallError {
    fn runtime(message: impl Into<String>) -> Self {
        Self {
            status: ElaraStatus::ErrRuntime,
            message: message.into(),
        }
    }
}

impl fmt::Display for TailCallError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for TailCallError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceEntry {
    pub function: String,
    pub omitted_tail_calls: u32,
}

#[derive(Debug, Clone)]
struct Frame {
    function: String,
    omitted_tail_calls: u32,
}

#[derive(Debug, Default)]
pub struct TailCallRuntime {
    frames: Vec<Frame>,
    trace: Vec<TraceEntry>,
    max_depth: usize,
}

impl TailCallRuntime {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn enter_frame(&mut self, function: impl Into<String>) {
        self.frames.push(Frame {
            function: function.into(),
            omitted_tail_calls: 0,
        });
        self.max_depth = self.max_depth.max(self.frames.len());
    }

    pub fn tail_call(&mut self, target: impl Into<String>) -> Result<(), TailCallError> {
        let Some(frame) = self.frames.last_mut() else {
            return Err(TailCallError::runtime("No active call frame"));
        };
        frame.function = target.into();
        frame.omitted_tail_calls += 1;
        Ok(())
    }

    pub fn tail_call_native(
        &mut self,
        target: impl Into<String>,
        result: Value,
    ) -> Result<Value, TailCallError> {
        self.tail_call(target)?;
        Ok(result)
    }

    pub fn return_frame(&mut self, value: Value) -> Result<Value, TailCallError> {
        let Some(frame) = self.frames.pop() else {
            return Err(TailCallError::runtime("No active call frame"));
        };
        self.trace.push(TraceEntry {
            function: frame.function,
            omitted_tail_calls: frame.omitted_tail_calls,
        });
        Ok(value)
    }

    #[must_use]
    pub fn depth(&self) -> usize {
        self.frames.len()
    }

    #[must_use]
    pub const fn max_depth(&self) -> usize {
        self.max_depth
    }

    #[must_use]
    pub fn frame_names(&self) -> Vec<String> {
        self.frames
            .iter()
            .map(|frame| frame.function.clone())
            .collect()
    }

    #[must_use]
    pub fn trace(&self) -> &[TraceEntry] {
        &self.trace
    }
}
