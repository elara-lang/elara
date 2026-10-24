use core::mem::size_of;

use crate::ast::BinaryOp;
use crate::compiler::ARRAY_METHODS;
use crate::gc::GcAllocator;
use crate::status::ElaraStatus;
use crate::types::runtime::{value_enum_name, value_struct_name};
use crate::types::value_type_name;
use crate::value::{
    ARRAY_FLAG_FROZEN, MetamethodError, ObjArray, ObjString, ObjType, Value, array_set,
    metamethods, metamethods::tostring_metamethod,
};

use super::RaisedError;
use super::runtime::Vm;

fn runtime_error(message: impl Into<String>) -> RaisedError {
    RaisedError::runtime(message, Value::NIL)
}

fn map_array_error(error: crate::value::ArrayError) -> RaisedError {
    RaisedError::at(error.status, error.message, Value::NIL)
}

fn oom() -> RaisedError {
    RaisedError::at(ElaraStatus::ErrOom, "Out of memory", Value::NIL)
}

fn check_arity(function: &str, args: &[Value], expected: usize) -> Result<(), RaisedError> {
    if args.len() == expected {
        return Ok(());
    }
    let noun = if expected == 1 {
        "argument"
    } else {
        "arguments"
    };
    Err(runtime_error(format!(
        "array.{function} expects {expected} {noun}"
    )))
}

fn check_arity_range(
    function: &str,
    args: &[Value],
    min: usize,
    max: usize,
) -> Result<(), RaisedError> {
    if min == max {
        return check_arity(function, args, min);
    }
    if args.len() >= min && args.len() <= max {
        return Ok(());
    }
    Err(runtime_error(format!(
        "array.{function} expects {min} or {max} arguments"
    )))
}

fn array_argument(function: &str, value: Value) -> Result<*mut ObjArray, RaisedError> {
    if !value.is_obj_type(ObjType::Array) {
        return Err(runtime_error(format!("array.{function} expects an array")));
    }
    Ok(value.as_obj().cast::<ObjArray>())
}

fn ensure_mutable(function: &str, pointer: *mut ObjArray) -> Result<(), RaisedError> {
    // SAFETY: Callers pass a live ObjArray pointer.
    if unsafe { (*pointer).reserved & ARRAY_FLAG_FROZEN != 0 } {
        return Err(runtime_error("Cannot modify frozen table"));
    }
    let _ = function;
    Ok(())
}

fn index_value(value: Value) -> Result<i64, RaisedError> {
    if !value.is_int() {
        return Err(runtime_error(format!(
            "Array index must be an int, got {}",
            value_type_name(value)
        )));
    }
    Ok(value.to_i64().unwrap_or(0))
}

fn normalize_index(len: i64, index: i64) -> i64 {
    if index < 0 {
        len.saturating_add(index)
    } else {
        index
    }
}

fn array_values(pointer: *mut ObjArray) -> Vec<Value> {
    // SAFETY: Callers pass a live ObjArray; data owns len initialized slots.
    unsafe {
        let array = &*pointer;
        if array.data.is_null() || array.len == 0 {
            Vec::new()
        } else {
            core::slice::from_raw_parts(array.data, array.len as usize).to_vec()
        }
    }
}

fn ensure_capacity(
    pointer: *mut ObjArray,
    needed: u32,
    alloc: &mut GcAllocator,
) -> Result<(), RaisedError> {
    // SAFETY: Callers pass a live ObjArray.
    let (capacity, data) = unsafe {
        let array = &*pointer;
        (array.capacity, array.data)
    };
    if needed <= capacity {
        return Ok(());
    }
    let mut new_capacity = capacity.max(4);
    while new_capacity < needed {
        new_capacity = new_capacity.checked_mul(2).ok_or_else(oom)?;
    }
    let old_bytes = (capacity as usize)
        .checked_mul(size_of::<Value>())
        .ok_or_else(oom)?;
    let new_bytes = (new_capacity as usize)
        .checked_mul(size_of::<Value>())
        .ok_or_else(oom)?;
    // SAFETY: `data` was allocated with `old_bytes` (or is null when capacity
    // is zero), and `new_bytes` is larger.
    let Some(raw) = (unsafe { alloc.realloc_bytes(data.cast::<u8>(), old_bytes, new_bytes) })
    else {
        return Err(oom());
    };
    let new_data = raw.as_ptr().cast::<Value>();
    // SAFETY: `new_data` owns `new_capacity` slots; initialize the tail.
    unsafe {
        for index in capacity..new_capacity {
            new_data.add(index as usize).write(Value::NIL);
        }
        (*pointer).data = new_data;
        (*pointer).capacity = new_capacity;
    }
    Ok(())
}

fn string_bytes(value: Value) -> Option<Vec<u8>> {
    if !value.is_obj_type(ObjType::String) {
        return None;
    }
    // SAFETY: The value tag was verified as ObjType::String.
    Some(unsafe { (*value.as_obj().cast::<ObjString>()).as_bytes().to_vec() })
}

fn value_to_string(vm: &mut Vm<'_>, value: Value) -> Result<Vec<u8>, RaisedError> {
    let mut bridge = |callee: Value, args: &[Value]| -> Result<Value, MetamethodError> {
        vm.call_value(callee, args)
            .map_err(|error| MetamethodError {
                status: error.status,
                message: error.message,
            })
    };
    if let Some(rendered) = tostring_metamethod(value, &mut bridge)
        .map_err(|error| RaisedError::at(error.status, error.message, Value::NIL))?
    {
        return Ok(string_bytes(rendered).unwrap_or_default());
    }
    let rendered = if value.is_nil() {
        "nil".to_string()
    } else if value.is_bool() {
        if value.as_bool() { "true" } else { "false" }.to_string()
    } else if let Some(integer) = value.to_i64() {
        integer.to_string()
    } else if value.is_float() {
        let number = value.as_f64();
        if number.is_nan() {
            "nan".to_string()
        } else if number == f64::INFINITY {
            "inf".to_string()
        } else if number == f64::NEG_INFINITY {
            "-inf".to_string()
        } else {
            number.to_string()
        }
    } else if let Some(bytes) = string_bytes(value) {
        return Ok(bytes);
    } else if value.is_lightud() || value.is_obj_type(ObjType::Userdata) || !value.is_obj() {
        "<userdata>".to_string()
    } else {
        match value.obj_type() {
            Some(ObjType::Tuple) => "<tuple>".to_string(),
            Some(ObjType::Array) => "<array>".to_string(),
            Some(ObjType::Table) => "<table>".to_string(),
            Some(ObjType::Closure | ObjType::NativeFn) => "<function>".to_string(),
            Some(ObjType::Fiber) => "<fiber>".to_string(),
            Some(ObjType::Struct) => value_struct_name(value)
                .map(|name| format!("<struct {name}>"))
                .unwrap_or_else(|| "<struct>".to_string()),
            Some(ObjType::Enum) => value_enum_name(value)
                .map(|name| format!("<enum {name}>"))
                .unwrap_or_else(|| "<enum>".to_string()),
            _ => "<userdata>".to_string(),
        }
    };
    Ok(rendered.into_bytes())
}

fn sort_before(
    vm: &mut Vm<'_>,
    comparator: Option<Value>,
    left: Value,
    right: Value,
) -> Result<bool, RaisedError> {
    if let Some(comparator) = comparator {
        let (callable, args) = if comparator.is_obj_type(ObjType::Table) {
            (
                metamethods::lookup_metamethod(comparator, "__call").unwrap_or(comparator),
                vec![comparator, left, right],
            )
        } else {
            (comparator, vec![left, right])
        };
        let result = vm.call_value(callable, &args)?;
        return Ok(result.is_truthy());
    }
    vm.compare_value(BinaryOp::Lt, left, right)
}

fn stable_sort_values(
    vm: &mut Vm<'_>,
    values: &mut [Value],
    comparator: Option<Value>,
) -> Result<(), RaisedError> {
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
                if sort_before(vm, comparator, values[right], values[left])? {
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

pub(super) fn array_method_native(
    vm: &mut Vm<'_>,
    args: &[Value],
    data: usize,
) -> Result<Value, RaisedError> {
    let method = ARRAY_METHODS
        .get(data)
        .copied()
        .ok_or_else(|| runtime_error("Unknown array method"))?;
    match method {
        "push" => {
            check_arity("push", args, 2)?;
            let pointer = array_argument("push", args[0])?;
            ensure_mutable("push", pointer)?;
            // SAFETY: `pointer` is a live ObjArray.
            let len = unsafe { (*pointer).len };
            array_set(
                args[0],
                Value::from_i48(i64::from(len)),
                args[1],
                &mut *vm.alloc,
            )
            .map_err(map_array_error)?;
            Ok(Value::from_i48(i64::from(len + 1)))
        }
        "pop" => {
            check_arity("pop", args, 1)?;
            let pointer = array_argument("pop", args[0])?;
            ensure_mutable("pop", pointer)?;
            // SAFETY: `pointer` is a live ObjArray.
            unsafe {
                let len = (*pointer).len;
                if len == 0 {
                    return Ok(Value::NIL);
                }
                let data = (*pointer).data;
                let value = *data.add(len as usize - 1);
                *data.add(len as usize - 1) = Value::NIL;
                (*pointer).len = len - 1;
                (*pointer).version = (*pointer).version.wrapping_add(1);
                Ok(value)
            }
        }
        "insert" => {
            check_arity("insert", args, 3)?;
            let pointer = array_argument("insert", args[0])?;
            ensure_mutable("insert", pointer)?;
            let index = index_value(args[1])?;
            // SAFETY: `pointer` is a live ObjArray.
            let len = unsafe { (*pointer).len };
            let normalized = normalize_index(i64::from(len), index);
            if normalized < 0 || normalized > i64::from(len) {
                return Err(runtime_error("Array index out of bounds"));
            }
            let slot = normalized as usize;
            let needed = len.checked_add(1).ok_or_else(oom)?;
            ensure_capacity(pointer, needed, &mut *vm.alloc)?;
            // SAFETY: `ensure_capacity` guarantees needed slots and slot <= len.
            unsafe {
                let data = (*pointer).data;
                for current in (slot..len as usize).rev() {
                    *data.add(current + 1) = *data.add(current);
                }
                *data.add(slot) = args[2];
                (*pointer).len = needed;
                (*pointer).version = (*pointer).version.wrapping_add(1);
            }
            Ok(Value::NIL)
        }
        "remove" => {
            check_arity("remove", args, 2)?;
            let pointer = array_argument("remove", args[0])?;
            ensure_mutable("remove", pointer)?;
            let index = index_value(args[1])?;
            // SAFETY: `pointer` is a live ObjArray.
            let len = unsafe { (*pointer).len };
            let normalized = normalize_index(i64::from(len), index);
            if normalized < 0 || normalized >= i64::from(len) {
                return Err(runtime_error("Array index out of bounds"));
            }
            let slot = normalized as usize;
            // SAFETY: `slot < len` and data owns len initialized slots.
            unsafe {
                let data = (*pointer).data;
                let value = *data.add(slot);
                for current in slot..len as usize - 1 {
                    *data.add(current) = *data.add(current + 1);
                }
                *data.add(len as usize - 1) = Value::NIL;
                (*pointer).len = len - 1;
                (*pointer).version = (*pointer).version.wrapping_add(1);
                Ok(value)
            }
        }
        "slice" => {
            check_arity_range("slice", args, 2, 3)?;
            let pointer = array_argument("slice", args[0])?;
            let start = index_value(args[1])?;
            // SAFETY: `pointer` is a live ObjArray.
            let len = i64::from(unsafe { (*pointer).len });
            let end = match args.get(2) {
                Some(value) => index_value(*value)?,
                None => len,
            };
            let normalize = |index: i64| {
                let normalized = if index < 0 { len + index } else { index };
                normalized.clamp(0, len)
            };
            let start = normalize(start);
            let end = normalize(end);
            if start >= end {
                return vm.new_array(&[]);
            }
            // SAFETY: start <= end <= len and data owns len initialized slots.
            let values = unsafe {
                let data = (*pointer).data;
                core::slice::from_raw_parts(data.add(start as usize), (end - start) as usize)
                    .to_vec()
            };
            vm.new_array(&values)
        }
        "contains" => {
            check_arity("contains", args, 2)?;
            let pointer = array_argument("contains", args[0])?;
            let values = array_values(pointer);
            Ok(Value::from_bool(
                values.iter().any(|value| value.val_equal(args[1])),
            ))
        }
        "join" => {
            check_arity_range("join", args, 1, 2)?;
            let pointer = array_argument("join", args[0])?;
            let separator = match args.get(1) {
                Some(value) => {
                    let Some(bytes) = string_bytes(*value) else {
                        return Err(runtime_error("array.join expects a string separator"));
                    };
                    bytes
                }
                None => Vec::new(),
            };
            let values = array_values(pointer);
            let mut output = Vec::new();
            for (index, value) in values.iter().enumerate() {
                if index > 0 && !separator.is_empty() {
                    output.extend_from_slice(&separator);
                }
                let rendered = value_to_string(vm, *value)?;
                output.extend_from_slice(&rendered);
            }
            vm.new_string(&output)
        }
        "reverse" => {
            check_arity("reverse", args, 1)?;
            let pointer = array_argument("reverse", args[0])?;
            ensure_mutable("reverse", pointer)?;
            // SAFETY: `pointer` is a live ObjArray.
            unsafe {
                let len = (*pointer).len as usize;
                let data = (*pointer).data;
                if !data.is_null() {
                    let mut left = 0usize;
                    let mut right = len;
                    while left + 1 < right {
                        right -= 1;
                        let temporary = *data.add(left);
                        *data.add(left) = *data.add(right);
                        *data.add(right) = temporary;
                        left += 1;
                    }
                }
                (*pointer).version = (*pointer).version.wrapping_add(1);
            }
            Ok(args[0])
        }
        "sort" => {
            check_arity_range("sort", args, 1, 2)?;
            let pointer = array_argument("sort", args[0])?;
            ensure_mutable("sort", pointer)?;
            let comparator = match args.get(1) {
                Some(value) => {
                    if !vm.is_callable(*value) {
                        return Err(runtime_error("array.sort expects a function comparator"));
                    }
                    Some(*value)
                }
                None => None,
            };
            let mut values = array_values(pointer);
            stable_sort_values(vm, &mut values, comparator)?;
            // SAFETY: `pointer` is a live ObjArray and `values` was snapshotted.
            unsafe {
                let len = (*pointer).len as usize;
                let data = (*pointer).data;
                if !data.is_null() {
                    for (index, value) in values.iter().enumerate().take(len) {
                        *data.add(index) = *value;
                    }
                }
                (*pointer).version = (*pointer).version.wrapping_add(1);
            }
            Ok(args[0])
        }
        "copy" => {
            check_arity("copy", args, 1)?;
            let pointer = array_argument("copy", args[0])?;
            let values = array_values(pointer);
            vm.new_array(&values)
        }
        "clear" => {
            check_arity("clear", args, 1)?;
            let pointer = array_argument("clear", args[0])?;
            ensure_mutable("clear", pointer)?;
            // SAFETY: `pointer` is a live ObjArray.
            unsafe {
                let data = (*pointer).data;
                if !data.is_null() {
                    for index in 0..(*pointer).len as usize {
                        *data.add(index) = Value::NIL;
                    }
                }
                (*pointer).len = 0;
                (*pointer).version = (*pointer).version.wrapping_add(1);
            }
            Ok(Value::NIL)
        }
        "concat" => {
            check_arity("concat", args, 2)?;
            let left = array_argument("concat", args[0])?;
            let right = array_argument("concat", args[1])?;
            let mut values = array_values(left);
            values.extend(array_values(right));
            vm.new_array(&values)
        }
        _ => Err(runtime_error(format!(
            "Attempt to call method '{method}' on array"
        ))),
    }
}
