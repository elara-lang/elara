use crate::status::ElaraStatus;
use crate::value::{GcHeader, ObjArray, ObjTuple, ObjType, Value};

use super::callable::CallError;
use super::destructure::MatchAllocator;

fn runtime(message: impl Into<String>) -> CallError {
    CallError {
        status: ElaraStatus::ErrRuntime,
        message: message.into(),
    }
}

pub fn collect_variadic_rest(
    args: &[Value],
    fixed_params: usize,
    allocator: &mut MatchAllocator<'_>,
) -> Result<Value, CallError> {
    if args.len() < fixed_params {
        return Err(runtime(format!(
            "Wrong number of arguments: expected at least {fixed_params}, got {}",
            args.len()
        )));
    }
    let rest = &args[fixed_params..];
    let Some(array) = ObjArray::from_values(
        allocator.alloc,
        allocator.all_objects,
        allocator.gc_color,
        rest,
    ) else {
        return Err(CallError {
            status: ElaraStatus::ErrOom,
            message: "Out of memory".to_string(),
        });
    };
    Ok(Value::from_obj(array.cast::<GcHeader>(), ObjType::Array))
}

pub fn expand_spread_values(items: &[(Value, bool)]) -> Result<Vec<Value>, CallError> {
    let mut expanded = Vec::new();
    for (value, spread) in items {
        if !*spread {
            expanded.push(*value);
            continue;
        }
        if !value.is_obj_type(ObjType::Array) {
            return Err(runtime("Spread value must be an array"));
        }
        // SAFETY: The value tag was verified as ObjType::Array.
        let (data, len) = unsafe {
            let array = &*value.as_obj().cast::<ObjArray>();
            (array.data, array.len as usize)
        };
        if data.is_null() {
            continue;
        }
        for index in 0..len {
            // SAFETY: `index < len` and `data` owns at least `len`
            // initialized Value slots.
            expanded.push(unsafe { *data.add(index) });
        }
    }
    Ok(expanded)
}

pub fn construct_array(
    items: &[(Value, bool)],
    allocator: &mut MatchAllocator<'_>,
) -> Result<Value, CallError> {
    let values = expand_spread_values(items)?;
    let Some(array) = ObjArray::from_values(
        allocator.alloc,
        allocator.all_objects,
        allocator.gc_color,
        &values,
    ) else {
        return Err(CallError {
            status: ElaraStatus::ErrOom,
            message: "Out of memory".to_string(),
        });
    };
    Ok(Value::from_obj(array.cast::<GcHeader>(), ObjType::Array))
}

pub fn construct_tuple(
    values: &[Value],
    allocator: &mut MatchAllocator<'_>,
) -> Result<Value, CallError> {
    let Some(tuple) = ObjTuple::from_values(
        allocator.alloc,
        allocator.all_objects,
        allocator.gc_color,
        values,
    ) else {
        return Err(CallError {
            status: ElaraStatus::ErrOom,
            message: "Out of memory".to_string(),
        });
    };
    Ok(Value::from_obj(tuple.cast::<GcHeader>(), ObjType::Tuple))
}
