use crate::ast::BinaryOp;
use crate::compiler::is_callable_value;
use crate::value::{
    ObjArray, ObjString, ObjType, OperatorContext, OperatorError, Value, binary_operator,
    lookup_metamethod,
};
use crate::vm::{PreludeContext, PreludeRuntime};

use super::{ArrayContext, ArrayError, ArrayInvoker, ArrayModule, ensure_mutable};

impl ArrayModule {
    pub fn contains(&self, args: &[Value]) -> Result<Value, ArrayError> {
        Self::check_arity("contains", args, 2)?;
        let array = Self::array_argument("contains", args[0])?;
        let values = array_values(array.as_obj().cast::<ObjArray>());
        Ok(Value::from_bool(
            values.iter().any(|element| element.val_equal(args[1])),
        ))
    }

    pub fn join(
        &self,
        context: &mut ArrayContext<'_>,
        args: &[Value],
        invoke: &mut ArrayInvoker<'_>,
    ) -> Result<Value, ArrayError> {
        Self::check_arity_range("join", args, 1, 2)?;
        let array = Self::array_argument("join", args[0])?;
        let separator: &[u8] = match args.get(1) {
            Some(value) => {
                if !value.is_obj_type(ObjType::String) {
                    return Err(ArrayError::runtime("array.join expects a string separator"));
                }
                // SAFETY: The value was verified as ObjType::String.
                unsafe { (*value.as_obj().cast::<ObjString>()).as_bytes() }
            }
            None => &[],
        };
        let values = array_values(array.as_obj().cast::<ObjArray>());
        let rendered = {
            let mut prelude_context = PreludeContext::new(
                &mut *context.alloc,
                &mut *context.all_objects,
                &mut *context.pool,
                context.gc_color,
            );
            let prelude = PreludeRuntime::new();
            let mut output = Vec::new();
            for (index, value) in values.iter().enumerate() {
                if index > 0 && !separator.is_empty() {
                    output.extend_from_slice(separator);
                }
                let rendered = prelude
                    .tostring(&mut prelude_context, &[*value], invoke)
                    .map_err(ArrayError::from_raised)?;
                // SAFETY: Prelude tostring always returns an ObjType::String.
                let bytes = unsafe { (*rendered.as_obj().cast::<ObjString>()).as_bytes() };
                output.extend_from_slice(bytes);
            }
            output
        };
        context.new_string(&rendered)
    }

    pub fn reverse(&self, args: &[Value]) -> Result<Value, ArrayError> {
        Self::check_arity("reverse", args, 1)?;
        let array = Self::array_argument("reverse", args[0])?;
        let pointer = array.as_obj().cast::<ObjArray>();
        ensure_mutable(pointer)?;
        // SAFETY: `array_argument` verified this value is a live ObjArray.
        unsafe {
            let array = &mut *pointer;
            if !array.data.is_null() {
                let mut left = 0usize;
                let mut right = array.len as usize;
                while left + 1 < right {
                    right -= 1;
                    let temporary = *array.data.add(left);
                    *array.data.add(left) = *array.data.add(right);
                    *array.data.add(right) = temporary;
                    left += 1;
                }
            }
            array.version = array.version.wrapping_add(1);
        }
        Ok(array)
    }

    pub fn sort(
        &self,
        context: &mut ArrayContext<'_>,
        args: &[Value],
        invoke: &mut ArrayInvoker<'_>,
    ) -> Result<Value, ArrayError> {
        Self::check_arity_range("sort", args, 1, 2)?;
        let array = Self::array_argument("sort", args[0])?;
        let pointer = array.as_obj().cast::<ObjArray>();
        ensure_mutable(pointer)?;
        let comparator = match args.get(1) {
            Some(value) => {
                if !is_callable_value(*value) {
                    return Err(ArrayError::runtime(
                        "array.sort expects a function comparator",
                    ));
                }
                Some(*value)
            }
            None => None,
        };
        let mut values = array_values(pointer);
        if let Some(comparator) = comparator {
            stable_sort(&mut values, |left, right| {
                let callable = if comparator.is_obj_type(ObjType::Table) {
                    lookup_metamethod(comparator, "__call").unwrap_or(comparator)
                } else {
                    comparator
                };
                let arguments = if comparator.is_obj_type(ObjType::Table) {
                    vec![comparator, left, right]
                } else {
                    vec![left, right]
                };
                let result = invoke(callable, &arguments).map_err(ArrayError::from_raised)?;
                Ok(result.is_truthy())
            })?;
        } else {
            let mut operator_context = OperatorContext::new(
                &mut *context.alloc,
                &mut *context.all_objects,
                &mut *context.pool,
                context.gc_color,
            );
            let mut bridge = |callee: Value, arguments: &[Value]| {
                invoke(callee, arguments).map_err(|error| OperatorError {
                    status: error.status,
                    message: error.message,
                })
            };
            stable_sort(&mut values, |left, right| {
                let result = binary_operator(
                    BinaryOp::Lt,
                    left,
                    right,
                    &mut operator_context,
                    &mut bridge,
                )
                .map_err(|error| ArrayError {
                    status: error.status,
                    message: error.message,
                })?;
                Ok(result.is_truthy())
            })?;
        }
        // SAFETY: `array_argument` verified this value is a live ObjArray and
        // each callback returns before the values are written back.
        unsafe {
            let array = &mut *pointer;
            if !array.data.is_null() {
                for (index, value) in values.iter().enumerate().take(array.len as usize) {
                    *array.data.add(index) = *value;
                }
            }
            array.version = array.version.wrapping_add(1);
        }
        Ok(array)
    }
}

fn array_values(pointer: *mut ObjArray) -> Vec<Value> {
    // SAFETY: Callers pass a live ObjArray; `data` owns `len` initialized
    // Value slots when non-null.
    unsafe {
        let array = &*pointer;
        if array.data.is_null() || array.len == 0 {
            Vec::new()
        } else {
            core::slice::from_raw_parts(array.data, array.len as usize).to_vec()
        }
    }
}

fn stable_sort(
    values: &mut [Value],
    mut comes_before: impl FnMut(Value, Value) -> Result<bool, ArrayError>,
) -> Result<(), ArrayError> {
    let len = values.len();
    if len <= 1 {
        return Ok(());
    }
    let mut buffer = vec![Value::NIL; len];
    let mut width = 1usize;
    while width < len {
        let mut start = 0usize;
        while start < len {
            let middle = (start + width).min(len);
            let end = start.saturating_add(width.saturating_mul(2)).min(len);
            let mut left = start;
            let mut right = middle;
            let mut output = start;
            while left < middle && right < end {
                if comes_before(values[right], values[left])? {
                    buffer[output] = values[right];
                    right += 1;
                } else {
                    buffer[output] = values[left];
                    left += 1;
                }
                output += 1;
            }
            while left < middle {
                buffer[output] = values[left];
                left += 1;
                output += 1;
            }
            while right < end {
                buffer[output] = values[right];
                right += 1;
                output += 1;
            }
            start = end;
        }
        values.copy_from_slice(&buffer);
        width = width.saturating_mul(2);
    }
    Ok(())
}
