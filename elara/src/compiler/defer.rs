use core::fmt;

use crate::status::ElaraStatus;
use crate::value::{MetamethodError, MetamethodInvoker, Value, close_value};
use crate::vm::skips_defer_hooks;

#[derive(Debug, Clone, PartialEq)]
pub enum DeferEntry {
    Block(Value),
    Close(Value),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeferFailure {
    pub status: ElaraStatus,
    pub message: String,
    pub value: Value,
}

impl DeferFailure {
    #[must_use]
    pub fn new(status: ElaraStatus, message: impl Into<String>, value: Value) -> Self {
        Self {
            status,
            message: message.into(),
            value,
        }
    }

    #[must_use]
    pub fn runtime(message: impl Into<String>, value: Value) -> Self {
        Self::new(ElaraStatus::ErrRuntime, message, value)
    }

    fn from_metamethod(error: MetamethodError, value: Value) -> Self {
        Self {
            status: error.status,
            message: error.message,
            value,
        }
    }
}

impl fmt::Display for DeferFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for DeferFailure {}

pub type DeferInvoker<'a> = dyn FnMut(Value, &[Value]) -> Result<Value, DeferFailure> + 'a;

#[derive(Debug, Default)]
pub struct DeferStack {
    entries: Vec<DeferEntry>,
}

impl DeferStack {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_block(&mut self, closure: Value) {
        self.entries.push(DeferEntry::Block(closure));
    }

    pub fn push_close(&mut self, value: Value) {
        self.entries.push(DeferEntry::Close(value));
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn drain(
        &mut self,
        err: Value,
        invoke: &mut MetamethodInvoker<'_>,
    ) -> Result<(), MetamethodError> {
        while let Some(entry) = self.entries.pop() {
            match entry {
                DeferEntry::Block(closure) => {
                    let _ = invoke(closure, &[])?;
                }
                DeferEntry::Close(value) => close_value(value, err, invoke)?,
            }
        }
        Ok(())
    }
}

#[derive(Debug, Default)]
pub struct DeferRuntime {
    scopes: Vec<Vec<DeferEntry>>,
    frames: Vec<usize>,
}

impl DeferRuntime {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn enter_frame(&mut self) {
        self.frames.push(self.scopes.len());
        self.scopes.push(Vec::new());
    }

    pub fn enter_scope(&mut self) {
        self.scopes.push(Vec::new());
    }

    #[must_use]
    pub fn scope_depth(&self) -> usize {
        self.scopes.len()
    }

    #[must_use]
    pub fn frame_depth(&self) -> usize {
        self.frames.len()
    }

    pub fn push_block(&mut self, closure: Value) {
        self.ensure_scope();
        if let Some(scope) = self.scopes.last_mut() {
            scope.push(DeferEntry::Block(closure));
        }
    }

    pub fn push_close(&mut self, value: Value) {
        self.ensure_scope();
        if let Some(scope) = self.scopes.last_mut() {
            scope.push(DeferEntry::Close(value));
        }
    }

    pub fn exit_block(&mut self, invoke: &mut DeferInvoker<'_>) -> Result<(), DeferFailure> {
        self.ensure_scope();
        let entries = self.scopes.pop().unwrap_or_default();
        match Self::run_entries(entries, None, invoke)? {
            Some(failure) => Err(failure),
            None => Ok(()),
        }
    }

    pub fn break_to(
        &mut self,
        target_depth: usize,
        invoke: &mut DeferInvoker<'_>,
    ) -> Result<(), DeferFailure> {
        self.drain_scopes_to(target_depth, None, invoke)
    }

    pub fn continue_to(
        &mut self,
        target_depth: usize,
        invoke: &mut DeferInvoker<'_>,
    ) -> Result<(), DeferFailure> {
        self.drain_scopes_to(target_depth, None, invoke)
    }

    pub fn return_from_frame(&mut self, invoke: &mut DeferInvoker<'_>) -> Result<(), DeferFailure> {
        let base = self.frames.last().copied().unwrap_or(0);
        let result = self.drain_scopes_to(base, None, invoke);
        if !self.frames.is_empty() {
            self.frames.pop();
        }
        result
    }

    pub fn unwind_scope(
        &mut self,
        failure: DeferFailure,
        invoke: &mut DeferInvoker<'_>,
    ) -> Result<(), DeferFailure> {
        self.ensure_scope();
        if skips_defer_hooks(failure.status) {
            self.scopes.pop();
            return Err(failure);
        }
        self.drain_scopes_to(self.scopes.len() - 1, Some(failure), invoke)
    }

    pub fn unwind_frame(
        &mut self,
        failure: DeferFailure,
        invoke: &mut DeferInvoker<'_>,
    ) -> Result<(), DeferFailure> {
        let base = self.frames.last().copied().unwrap_or(0);
        if skips_defer_hooks(failure.status) {
            self.scopes.truncate(base);
            if !self.frames.is_empty() {
                self.frames.pop();
            }
            return Err(failure);
        }
        let result = self.drain_scopes_to(base, Some(failure), invoke);
        if !self.frames.is_empty() {
            self.frames.pop();
        }
        result
    }

    pub fn unwind_all(
        &mut self,
        failure: DeferFailure,
        invoke: &mut DeferInvoker<'_>,
    ) -> Result<(), DeferFailure> {
        if skips_defer_hooks(failure.status) {
            self.scopes.clear();
            self.frames.clear();
            return Err(failure);
        }
        let result = self.drain_scopes_to(0, Some(failure), invoke);
        self.frames.clear();
        result
    }

    pub fn unwind_to_host(
        &mut self,
        failure: DeferFailure,
        invoke: &mut DeferInvoker<'_>,
    ) -> Result<(), DeferFailure> {
        self.unwind_all(failure, invoke)
    }

    pub fn exit_fiber(&mut self, invoke: &mut DeferInvoker<'_>) -> Result<(), DeferFailure> {
        let result = self.drain_scopes_to(0, None, invoke);
        self.frames.clear();
        result
    }

    fn ensure_scope(&mut self) {
        if self.scopes.is_empty() {
            self.enter_frame();
        }
    }

    fn drain_scopes_to(
        &mut self,
        target_depth: usize,
        running: Option<DeferFailure>,
        invoke: &mut DeferInvoker<'_>,
    ) -> Result<(), DeferFailure> {
        let mut running = running;
        while self.scopes.len() > target_depth {
            let entries = self.scopes.pop().unwrap_or_default();
            match Self::run_entries(entries, running, invoke) {
                Ok(next) => running = next,
                Err(limit) => {
                    self.scopes.truncate(target_depth);
                    return Err(limit);
                }
            }
        }
        match running {
            Some(failure) => Err(failure),
            None => Ok(()),
        }
    }

    fn run_entries(
        entries: Vec<DeferEntry>,
        running: Option<DeferFailure>,
        invoke: &mut DeferInvoker<'_>,
    ) -> Result<Option<DeferFailure>, DeferFailure> {
        let mut running = running;
        for entry in entries.into_iter().rev() {
            let err = running.as_ref().map_or(Value::NIL, |failure| failure.value);
            let result = match entry {
                DeferEntry::Block(closure) => invoke(closure, &[]).map(|_| ()),
                DeferEntry::Close(value) => Self::close_hook(value, err, invoke),
            };
            if let Err(failure) = result {
                let limit = skips_defer_hooks(failure.status);
                running = Some(failure);
                if limit {
                    return Err(running.expect("hook failure"));
                }
            }
        }
        Ok(running)
    }

    fn close_hook(
        value: Value,
        err: Value,
        invoke: &mut DeferInvoker<'_>,
    ) -> Result<(), DeferFailure> {
        let (result, hook_failure) = {
            let mut hook_failure: Option<DeferFailure> = None;
            let result = {
                let mut bridge =
                    |callee: Value, args: &[Value]| -> Result<Value, MetamethodError> {
                        match invoke(callee, args) {
                            Ok(value) => Ok(value),
                            Err(failure) => {
                                let error = MetamethodError {
                                    status: failure.status,
                                    message: failure.message.clone(),
                                };
                                hook_failure = Some(failure);
                                Err(error)
                            }
                        }
                    };
                close_value(value, err, &mut bridge)
            };
            (result, hook_failure)
        };
        match result {
            Ok(()) => Ok(()),
            Err(error) => {
                Err(hook_failure
                    .unwrap_or_else(|| DeferFailure::from_metamethod(error, Value::NIL)))
            }
        }
    }
}
