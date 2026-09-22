use core::ptr::NonNull;

use crate::compiler::{DeferFailure, DeferInvoker, DeferRuntime};
use crate::gc::GcAllocator;
use crate::value::{GcHeader, InternPool, ObjString, ObjTuple, ObjType, Value};
use crate::vm::{RaisedError, is_catchable_status};

use super::{FiberError, FiberStatus, ObjFiber};

pub struct FiberContext<'a> {
    pub alloc: &'a mut GcAllocator,
    pub all_objects: &'a mut *mut GcHeader,
    pub pool: &'a mut InternPool,
    pub gc_color: u8,
}

impl<'a> FiberContext<'a> {
    pub fn new(
        alloc: &'a mut GcAllocator,
        all_objects: &'a mut *mut GcHeader,
        pool: &'a mut InternPool,
        gc_color: u8,
    ) -> Self {
        Self {
            alloc,
            all_objects,
            pool,
            gc_color,
        }
    }
}

pub type FiberInvoker<'a> = dyn FnMut(Value, &[Value]) -> Result<Value, RaisedError> + 'a;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FiberStep {
    Return(Value),
    Yield(Value),
}

pub type FiberStepInvoker<'a> = dyn FnMut(Value, &[Value]) -> Result<FiberStep, RaisedError> + 'a;

struct FiberRecord {
    fiber: *mut ObjFiber,
    callable: Value,
    fixed_params: u8,
    started: bool,
    defers: DeferRuntime,
}

#[derive(Debug, Clone, Copy)]
pub struct FiberResume {
    pub fiber: *mut ObjFiber,
    pub caller: *mut ObjFiber,
    pub callable: Value,
    pub fixed_params: u8,
    pub first_resume: bool,
}

pub struct FiberRuntime {
    root: *mut ObjFiber,
    current: *mut ObjFiber,
    records: Vec<FiberRecord>,
    root_defers: DeferRuntime,
    status_suspended: *mut ObjString,
    status_running: *mut ObjString,
    status_normal: *mut ObjString,
    status_dead: *mut ObjString,
}

fn is_function_value(value: Value) -> bool {
    value.is_obj_type(ObjType::Closure) || value.is_obj_type(ObjType::NativeFn)
}

fn string_value(pointer: *mut ObjString) -> Value {
    let Some(header) = NonNull::new(pointer.cast::<GcHeader>()) else {
        return Value::NIL;
    };
    Value::from_obj(header, ObjType::String)
}

impl FiberRuntime {
    pub fn new(context: &mut FiberContext<'_>) -> Option<Self> {
        let root = {
            let alloc = &mut *context.alloc;
            let all_objects = &mut *context.all_objects;
            ObjFiber::new(alloc, all_objects, context.gc_color)?
        };
        let root = root.as_ptr();
        // SAFETY: `root` is a live ObjFiber allocated above.
        unsafe {
            (*root).status = FiberStatus::Running;
        }
        let status_suspended = {
            let alloc = &mut *context.alloc;
            let all_objects = &mut *context.all_objects;
            let pool = &mut *context.pool;
            pool.intern_always(alloc, all_objects, context.gc_color, b"suspended")?
        };
        let status_running = {
            let alloc = &mut *context.alloc;
            let all_objects = &mut *context.all_objects;
            let pool = &mut *context.pool;
            pool.intern_always(alloc, all_objects, context.gc_color, b"running")?
        };
        let status_normal = {
            let alloc = &mut *context.alloc;
            let all_objects = &mut *context.all_objects;
            let pool = &mut *context.pool;
            pool.intern_always(alloc, all_objects, context.gc_color, b"normal")?
        };
        let status_dead = {
            let alloc = &mut *context.alloc;
            let all_objects = &mut *context.all_objects;
            let pool = &mut *context.pool;
            pool.intern_always(alloc, all_objects, context.gc_color, b"dead")?
        };
        Some(Self {
            root,
            current: root,
            records: Vec::new(),
            root_defers: DeferRuntime::new(),
            status_suspended: status_suspended.as_ptr(),
            status_running: status_running.as_ptr(),
            status_normal: status_normal.as_ptr(),
            status_dead: status_dead.as_ptr(),
        })
    }

    #[must_use]
    pub fn root_fiber(&self) -> Value {
        string_fiber_value(self.root)
    }

    #[must_use]
    pub fn current_fiber(&self) -> Value {
        string_fiber_value(self.current)
    }

    pub fn create(
        &mut self,
        context: &mut FiberContext<'_>,
        callable: Value,
        fixed_params: u8,
        variadic: bool,
    ) -> Result<Value, FiberError> {
        if !is_function_value(callable) {
            return Err(FiberError::runtime("fiber.create expects a function"));
        }
        if variadic || fixed_params > 1 {
            return Err(FiberError::runtime(
                "fiber function must take zero or one parameter",
            ));
        }
        let fiber = {
            let alloc = &mut *context.alloc;
            let all_objects = &mut *context.all_objects;
            ObjFiber::new(alloc, all_objects, context.gc_color)
        }
        .ok_or_else(FiberError::oom)?;
        let pointer = fiber.as_ptr();
        self.records.push(FiberRecord {
            fiber: pointer,
            callable,
            fixed_params,
            started: false,
            defers: DeferRuntime::new(),
        });
        Ok(string_fiber_value(pointer))
    }

    pub fn status(&self, fiber: Value) -> Result<Value, FiberError> {
        if !fiber.is_obj_type(ObjType::Fiber) {
            return Err(FiberError::runtime("fiber.status expects a fiber"));
        }
        let pointer = fiber.as_obj().cast::<ObjFiber>();
        // SAFETY: The value tag was verified as ObjType::Fiber, so it points
        // to a live ObjFiber.
        let status = unsafe { (*pointer).status };
        let string = match status {
            FiberStatus::Suspended => self.status_suspended,
            FiberStatus::Running => self.status_running,
            FiberStatus::Normal => self.status_normal,
            FiberStatus::Dead => self.status_dead,
        };
        Ok(string_value(string))
    }

    pub fn push_block_defer(&mut self, closure: Value) {
        self.current_defers_mut().push_block(closure);
    }

    pub fn push_close_defer(&mut self, value: Value) {
        self.current_defers_mut().push_close(value);
    }

    fn current_defers_mut(&mut self) -> &mut DeferRuntime {
        let current = self.current;
        if current == self.root {
            &mut self.root_defers
        } else {
            &mut self
                .records
                .iter_mut()
                .find(|record| record.fiber == current)
                .expect("current fiber record")
                .defers
        }
    }

    fn defer_runtime_mut(&mut self, fiber: *mut ObjFiber) -> &mut DeferRuntime {
        if fiber == self.root {
            &mut self.root_defers
        } else {
            &mut self
                .records
                .iter_mut()
                .find(|record| record.fiber == fiber)
                .expect("fiber record")
                .defers
        }
    }

    pub fn begin_resume(&mut self, fiber: Value, value: Value) -> Result<FiberResume, FiberError> {
        if !fiber.is_obj_type(ObjType::Fiber) {
            return Err(FiberError::runtime("fiber.resume expects a fiber"));
        }
        let pointer = fiber.as_obj().cast::<ObjFiber>();
        // SAFETY: The value tag was verified as ObjType::Fiber, so it points
        // to a live ObjFiber.
        let status = unsafe { (*pointer).status };
        if status != FiberStatus::Suspended {
            return Err(FiberError::runtime("Cannot resume non-suspended fiber"));
        }
        let Some(record) = self
            .records
            .iter_mut()
            .find(|record| record.fiber == pointer)
        else {
            return Err(FiberError::runtime("Cannot resume non-suspended fiber"));
        };
        let caller = self.current;
        // SAFETY: `caller` and `pointer` point to live ObjFiber objects.
        unsafe {
            (*caller).status = FiberStatus::Normal;
            (*pointer).caller = caller;
            (*pointer).resume_value = value;
            (*pointer).resume_has_value = 1;
            (*pointer).status = FiberStatus::Running;
        }
        self.current = pointer;
        let first_resume = !record.started;
        record.started = true;
        Ok(FiberResume {
            fiber: pointer,
            caller,
            callable: record.callable,
            fixed_params: record.fixed_params,
            first_resume,
        })
    }

    pub fn finish_resume(
        &mut self,
        context: &mut FiberContext<'_>,
        token: FiberResume,
        outcome: Result<Value, RaisedError>,
    ) -> Result<Value, FiberError> {
        match outcome {
            Ok(value) => self.finish_step(context, token, Ok(FiberStep::Return(value))),
            Err(error) => self.finish_step(context, token, Err(error)),
        }
    }

    pub fn finish_step(
        &mut self,
        context: &mut FiberContext<'_>,
        token: FiberResume,
        outcome: Result<FiberStep, RaisedError>,
    ) -> Result<Value, FiberError> {
        let mut noop = |_: Value, _: &[Value]| -> Result<Value, DeferFailure> { Ok(Value::NIL) };
        self.finish_step_with_defers(context, token, outcome, &mut noop)
    }

    pub fn finish_step_with_defers(
        &mut self,
        context: &mut FiberContext<'_>,
        token: FiberResume,
        outcome: Result<FiberStep, RaisedError>,
        defer_invoke: &mut DeferInvoker<'_>,
    ) -> Result<Value, FiberError> {
        match outcome {
            Ok(FiberStep::Return(value)) => {
                let drain = self.defer_runtime_mut(token.fiber).exit_fiber(defer_invoke);
                // SAFETY: `token.fiber` and `token.caller` point to live
                // ObjFiber objects linked during `begin_resume`.
                unsafe {
                    (*token.fiber).close_upvalues();
                    (*token.fiber).status = FiberStatus::Dead;
                    (*token.fiber).caller = core::ptr::null_mut();
                    (*token.fiber).resume_has_value = 0;
                    (*token.caller).status = FiberStatus::Running;
                }
                self.current = token.caller;
                if let Err(failure) = drain {
                    return Err(FiberError {
                        status: failure.status,
                        message: failure.message,
                        payload: failure.value,
                    });
                }
                self.wrap_tuple(context, Value::TRUE, value)
            }
            Ok(FiberStep::Yield(value)) => {
                // SAFETY: `token.fiber` and `token.caller` point to live
                // ObjFiber objects linked during `begin_resume`.
                if unsafe { (*token.fiber).has_c_boundary() } {
                    unsafe {
                        (*token.fiber).close_upvalues();
                        (*token.fiber).status = FiberStatus::Dead;
                        (*token.fiber).caller = core::ptr::null_mut();
                        (*token.fiber).resume_has_value = 0;
                        (*token.caller).status = FiberStatus::Running;
                    }
                    self.current = token.caller;
                    return Err(FiberError::runtime(
                        "Cannot yield across C-FFI call boundary",
                    ));
                }
                unsafe {
                    (*token.fiber).status = FiberStatus::Suspended;
                    (*token.fiber).caller = core::ptr::null_mut();
                    (*token.fiber).resume_has_value = 0;
                    (*token.caller).status = FiberStatus::Running;
                }
                self.current = token.caller;
                self.wrap_tuple(context, Value::TRUE, value)
            }
            Err(error) => {
                let status = error.status;
                let message = error.message;
                let payload = error.payload;
                let failure = DeferFailure::new(status, message.clone(), payload);
                if is_catchable_status(status) {
                    let final_failure = match self
                        .defer_runtime_mut(token.fiber)
                        .unwind_to_host(failure, defer_invoke)
                    {
                        Err(failure) => failure,
                        Ok(()) => DeferFailure::new(status, message, payload),
                    };
                    // SAFETY: `token.fiber` and `token.caller` point to live
                    // ObjFiber objects linked during `begin_resume`.
                    unsafe {
                        (*token.fiber).close_upvalues();
                        (*token.fiber).status = FiberStatus::Dead;
                        (*token.fiber).caller = core::ptr::null_mut();
                        (*token.fiber).resume_has_value = 0;
                        (*token.caller).status = FiberStatus::Running;
                    }
                    self.current = token.caller;
                    self.wrap_tuple(context, Value::FALSE, final_failure.value)
                } else {
                    self.unwind_all_fibers_to_host(failure, defer_invoke);
                    Err(FiberError {
                        status,
                        message,
                        payload,
                    })
                }
            }
        }
    }

    fn unwind_all_fibers_to_host(
        &mut self,
        failure: DeferFailure,
        defer_invoke: &mut DeferInvoker<'_>,
    ) {
        let root = self.root;
        let _ = self
            .root_defers
            .unwind_to_host(failure.clone(), defer_invoke);
        // SAFETY: `root` points to a live ObjFiber.
        unsafe {
            (*root).close_upvalues();
            (*root).status = FiberStatus::Dead;
            (*root).caller = core::ptr::null_mut();
            (*root).resume_has_value = 0;
        }
        for record in &mut self.records {
            let _ = record.defers.unwind_to_host(failure.clone(), defer_invoke);
            // SAFETY: Each record points to a live ObjFiber.
            unsafe {
                (*record.fiber).close_upvalues();
                (*record.fiber).status = FiberStatus::Dead;
                (*record.fiber).caller = core::ptr::null_mut();
                (*record.fiber).resume_has_value = 0;
            }
        }
        self.current = root;
    }

    pub fn resume(
        &mut self,
        context: &mut FiberContext<'_>,
        fiber: Value,
        value: Value,
        invoke: &mut FiberInvoker<'_>,
    ) -> Result<Value, FiberError> {
        let mut step_invoke =
            |callee: Value, args: &[Value]| invoke(callee, args).map(FiberStep::Return);
        self.resume_step(context, fiber, value, &mut step_invoke)
    }

    pub fn resume_step(
        &mut self,
        context: &mut FiberContext<'_>,
        fiber: Value,
        value: Value,
        invoke: &mut FiberStepInvoker<'_>,
    ) -> Result<Value, FiberError> {
        let mut noop = |_: Value, _: &[Value]| -> Result<Value, DeferFailure> { Ok(Value::NIL) };
        self.resume_step_with_defers(context, fiber, value, invoke, &mut noop)
    }

    pub fn resume_step_with_defers(
        &mut self,
        context: &mut FiberContext<'_>,
        fiber: Value,
        value: Value,
        invoke: &mut FiberStepInvoker<'_>,
        defer_invoke: &mut DeferInvoker<'_>,
    ) -> Result<Value, FiberError> {
        let token = self.begin_resume(fiber, value)?;
        let outcome = if token.first_resume {
            if token.fixed_params == 1 {
                invoke(token.callable, &[value])
            } else {
                invoke(token.callable, &[])
            }
        } else {
            invoke(token.callable, &[value])
        };
        self.finish_step_with_defers(context, token, outcome, defer_invoke)
    }

    pub fn yield_root(&mut self, value: Value) -> Result<Value, FiberError> {
        let current = self.current;
        // SAFETY: `current` points to a live ObjFiber.
        let caller = unsafe { (*current).caller };
        if !caller.is_null() {
            return Err(FiberError::runtime("yield outside root fiber"));
        }
        // SAFETY: `current` points to a live ObjFiber.
        if unsafe { (*current).has_c_boundary() } {
            return Err(FiberError::runtime(
                "Cannot yield across C-FFI call boundary",
            ));
        }
        // SAFETY: `current` points to the root ObjFiber.
        unsafe {
            (*current).status = FiberStatus::Suspended;
            (*current).resume_value = value;
            (*current).resume_has_value = 1;
        }
        Ok(value)
    }

    pub fn resume_root(&mut self, value: Value) -> Result<Value, FiberError> {
        let current = self.current;
        // SAFETY: `current` points to a live ObjFiber.
        let status = unsafe { (*current).status };
        if status != FiberStatus::Suspended {
            return Err(FiberError::runtime("Cannot resume non-suspended fiber"));
        }
        // SAFETY: `current` points to the suspended root ObjFiber.
        unsafe {
            (*current).status = FiberStatus::Running;
            (*current).resume_value = value;
            (*current).resume_has_value = 1;
        }
        Ok(value)
    }

    fn wrap_tuple(
        &self,
        context: &mut FiberContext<'_>,
        tag: Value,
        payload: Value,
    ) -> Result<Value, FiberError> {
        let alloc = &mut *context.alloc;
        let all_objects = &mut *context.all_objects;
        let Some(tuple) =
            ObjTuple::from_values(alloc, all_objects, context.gc_color, &[tag, payload])
        else {
            return Err(FiberError::oom());
        };
        Ok(Value::from_obj(tuple.cast::<GcHeader>(), ObjType::Tuple))
    }
}

fn string_fiber_value(pointer: *mut ObjFiber) -> Value {
    let Some(header) = NonNull::new(pointer.cast::<GcHeader>()) else {
        return Value::NIL;
    };
    Value::from_obj(header, ObjType::Fiber)
}
