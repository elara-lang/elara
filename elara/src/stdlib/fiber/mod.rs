use crate::status::ElaraStatus;
use crate::value::{ObjType, Value};
use crate::vm::{FiberContext, FiberError, FiberInvoker, FiberRuntime, FiberStep, ObjFiber};

pub type FiberSignature<'a> = dyn FnMut(Value) -> (u8, bool) + 'a;

fn runtime_error(message: impl Into<String>) -> FiberError {
    FiberError {
        status: ElaraStatus::ErrRuntime,
        message: message.into(),
        payload: Value::NIL,
    }
}

#[derive(Debug, Default)]
pub struct FiberModule;

impl FiberModule {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    pub fn create(
        &self,
        runtime: &mut FiberRuntime,
        context: &mut FiberContext<'_>,
        args: &[Value],
        signature: &mut FiberSignature<'_>,
    ) -> Result<Value, FiberError> {
        if args.len() != 1 {
            return Err(runtime_error("fiber.create expects 1 argument"));
        }
        let callable = args[0];
        if !callable.is_obj_type(ObjType::Closure) && !callable.is_obj_type(ObjType::NativeFn) {
            return Err(runtime_error("fiber.create expects a function"));
        }
        let (fixed_params, variadic) = signature(callable);
        runtime.create(context, callable, fixed_params, variadic)
    }

    pub fn resume(
        &self,
        runtime: &mut FiberRuntime,
        context: &mut FiberContext<'_>,
        args: &[Value],
        invoke: &mut FiberInvoker<'_>,
    ) -> Result<Value, FiberError> {
        if args.is_empty() || args.len() > 2 {
            return Err(runtime_error("fiber.resume expects 1 or 2 arguments"));
        }
        let value = args.get(1).copied().unwrap_or(Value::NIL);
        runtime.resume(context, args[0], value, invoke)
    }

    pub fn yield_(
        &self,
        runtime: &mut FiberRuntime,
        args: &[Value],
    ) -> Result<FiberStep, FiberError> {
        if args.len() > 1 {
            return Err(runtime_error("fiber.yield expects 0 or 1 argument"));
        }
        let value = args.first().copied().unwrap_or(Value::NIL);
        let current = runtime.current_fiber();
        let pointer = current.as_obj().cast::<ObjFiber>();
        // SAFETY: `current` is a live ObjFiber value from the runtime.
        let caller = unsafe { (*pointer).caller };
        if caller.is_null() {
            runtime.yield_root(value)?;
        }
        Ok(FiberStep::Yield(value))
    }

    pub fn status(&self, runtime: &FiberRuntime, args: &[Value]) -> Result<Value, FiberError> {
        if args.len() != 1 {
            return Err(runtime_error("fiber.status expects 1 argument"));
        }
        runtime.status(args[0])
    }
}
