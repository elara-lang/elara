use crate::gc::GcAllocator;
use crate::status::ElaraStatus;
use crate::types::value_type_name;
use crate::value::{GcHeader, InternPool, ObjTuple, ObjType, Value};
use crate::vm::RaisedError;

pub struct PcallContext<'a> {
    pub alloc: &'a mut GcAllocator,
    pub all_objects: &'a mut *mut GcHeader,
    pub pool: &'a mut InternPool,
    pub gc_color: u8,
}

impl<'a> PcallContext<'a> {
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

pub type PcallInvoker<'a> = dyn FnMut(Value, &[Value]) -> Result<Value, RaisedError> + 'a;

fn is_function_value(value: Value) -> bool {
    value.is_obj_type(ObjType::Closure) || value.is_obj_type(ObjType::NativeFn)
}

fn intern_message(context: &mut PcallContext<'_>, message: &str) -> Result<Value, RaisedError> {
    let alloc = &mut *context.alloc;
    let all_objects = &mut *context.all_objects;
    let pool = &mut *context.pool;
    let Some(string) = pool.new_string(alloc, all_objects, context.gc_color, message.as_bytes())
    else {
        return Err(RaisedError::at(
            ElaraStatus::ErrOom,
            "Out of memory",
            Value::NIL,
        ));
    };
    Ok(Value::from_obj(string.cast::<GcHeader>(), ObjType::String))
}

fn wrap_tuple(
    context: &mut PcallContext<'_>,
    tag: Value,
    payload: Value,
) -> Result<Value, RaisedError> {
    let alloc = &mut *context.alloc;
    let all_objects = &mut *context.all_objects;
    let Some(tuple) = ObjTuple::from_values(alloc, all_objects, context.gc_color, &[tag, payload])
    else {
        return Err(RaisedError::at(
            ElaraStatus::ErrOom,
            "Out of memory",
            Value::NIL,
        ));
    };
    Ok(Value::from_obj(tuple.cast::<GcHeader>(), ObjType::Tuple))
}

fn invoke_target(
    callee: Value,
    args: &[Value],
    context: &mut PcallContext<'_>,
    invoke: &mut PcallInvoker<'_>,
) -> Result<Result<Value, RaisedError>, RaisedError> {
    if is_function_value(callee) {
        return Ok(invoke(callee, args));
    }
    if callee.is_obj_type(ObjType::Table)
        && let Some(callable) = crate::value::table::metamethod(callee, "__call")
    {
        if !is_function_value(callable) {
            let payload = intern_message(context, "__call must be a function")?;
            return Err(RaisedError::runtime("__call must be a function", payload));
        }
        let mut forwarded = Vec::with_capacity(args.len() + 1);
        forwarded.push(callee);
        forwarded.extend_from_slice(args);
        return Ok(invoke(callable, &forwarded));
    }
    let message = format!(
        "Attempt to call a non-function value ({})",
        value_type_name(callee)
    );
    let payload = intern_message(context, &message)?;
    Err(RaisedError::runtime(message, payload))
}

pub fn protected_call(
    callee: Option<Value>,
    args: &[Value],
    context: &mut PcallContext<'_>,
    invoke: &mut PcallInvoker<'_>,
) -> Result<Value, RaisedError> {
    let Some(callee) = callee else {
        let message = "pcall expects at least 1 argument";
        let payload = intern_message(context, message)?;
        return Err(RaisedError::runtime(message, payload));
    };
    let outcome = match invoke_target(callee, args, context, invoke)? {
        Ok(value) => (Value::TRUE, value),
        Err(error) => {
            if matches!(error.status, ElaraStatus::ErrGas | ElaraStatus::ErrOom) {
                return Err(error);
            }
            (Value::FALSE, error.payload)
        }
    };
    wrap_tuple(context, outcome.0, outcome.1)
}
