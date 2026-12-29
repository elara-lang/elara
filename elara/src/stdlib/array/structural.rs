use core::mem::size_of;

use crate::gc::GcAllocator;
use crate::value::{ObjArray, Value, array_set};

use super::{ArrayContext, ArrayError, ArrayModule, ensure_mutable};

impl ArrayModule {
    pub fn create(
        &self,
        context: &mut ArrayContext<'_>,
        args: &[Value],
    ) -> Result<Value, ArrayError> {
        Self::check_arity_range("new", args, 0, 1)?;
        let capacity = match args.first() {
            Some(value) => {
                if !value.is_int() {
                    return Err(ArrayError::runtime(
                        "array.new expects a non-negative capacity",
                    ));
                }
                let raw = value.to_i64().unwrap_or(-1);
                if raw < 0 {
                    return Err(ArrayError::runtime(
                        "array.new expects a non-negative capacity",
                    ));
                }
                usize::try_from(raw).map_err(|_| ArrayError::oom())?
            }
            None => 0,
        };
        context.new_array_with_capacity(capacity)
    }

    pub fn push(
        &self,
        context: &mut ArrayContext<'_>,
        args: &[Value],
    ) -> Result<Value, ArrayError> {
        Self::check_arity("push", args, 2)?;
        let array = Self::array_argument("push", args[0])?;
        let pointer = array.as_obj().cast::<ObjArray>();
        ensure_mutable(pointer)?;
        // SAFETY: `array_argument` verified this value is a live ObjArray.
        let len = unsafe { (*pointer).len };
        array_set(
            array,
            Value::from_i48(i64::from(len)),
            args[1],
            context.alloc,
        )
        .map_err(ArrayError::from_value_error)?;
        Ok(Value::from_i48(i64::from(len + 1)))
    }

    pub fn pop(&self, args: &[Value]) -> Result<Value, ArrayError> {
        Self::check_arity("pop", args, 1)?;
        let array = Self::array_argument("pop", args[0])?;
        let pointer = array.as_obj().cast::<ObjArray>();
        ensure_mutable(pointer)?;
        // SAFETY: `array_argument` verified this value is a live ObjArray.
        let len = unsafe { (*pointer).len };
        if len == 0 {
            return Ok(Value::NIL);
        }
        let index = (len - 1) as usize;
        // SAFETY: `index < len` and `data` owns `len` initialized Value slots.
        let value = unsafe {
            let data = (*pointer).data;
            let value = *data.add(index);
            *data.add(index) = Value::NIL;
            value
        };
        // SAFETY: `pointer` points to a live ObjArray.
        unsafe {
            let array = &mut *pointer;
            array.len = len - 1;
            array.version = array.version.wrapping_add(1);
        }
        Ok(value)
    }

    pub fn insert(
        &self,
        context: &mut ArrayContext<'_>,
        args: &[Value],
    ) -> Result<Value, ArrayError> {
        Self::check_arity("insert", args, 3)?;
        let array = Self::array_argument("insert", args[0])?;
        let pointer = array.as_obj().cast::<ObjArray>();
        ensure_mutable(pointer)?;
        let index = Self::index_argument(args[1])?;
        // SAFETY: `array_argument` verified this value is a live ObjArray.
        let len = unsafe { (*pointer).len };
        let normalized = normalize_index(i64::from(len), index);
        if normalized < 0 || normalized > i64::from(len) {
            return Err(ArrayError::runtime("Array index out of bounds"));
        }
        let slot = normalized as usize;
        let needed = len.checked_add(1).ok_or_else(ArrayError::oom)?;
        ensure_capacity(pointer, needed, context.alloc)?;
        // SAFETY: `ensure_capacity` ensures `needed` writable slots and `slot
        // <= len < needed`; shifting preserves all initialized elements.
        unsafe {
            let array = &mut *pointer;
            let data = array.data;
            for current in (slot..len as usize).rev() {
                *data.add(current + 1) = *data.add(current);
            }
            *data.add(slot) = args[2];
            array.len = needed;
            array.version = array.version.wrapping_add(1);
        }
        Ok(Value::NIL)
    }

    pub fn remove(&self, args: &[Value]) -> Result<Value, ArrayError> {
        Self::check_arity("remove", args, 2)?;
        let array = Self::array_argument("remove", args[0])?;
        let pointer = array.as_obj().cast::<ObjArray>();
        ensure_mutable(pointer)?;
        let index = Self::index_argument(args[1])?;
        // SAFETY: `array_argument` verified this value is a live ObjArray.
        let len = unsafe { (*pointer).len };
        let normalized = normalize_index(i64::from(len), index);
        if normalized < 0 || normalized >= i64::from(len) {
            return Err(ArrayError::runtime("Array index out of bounds"));
        }
        let slot = normalized as usize;
        // SAFETY: `slot < len` and `data` owns `len` initialized Value slots.
        unsafe {
            let array = &mut *pointer;
            let data = array.data;
            let value = *data.add(slot);
            for current in slot..len as usize - 1 {
                *data.add(current) = *data.add(current + 1);
            }
            *data.add(len as usize - 1) = Value::NIL;
            array.len = len - 1;
            array.version = array.version.wrapping_add(1);
            Ok(value)
        }
    }

    pub fn slice(
        &self,
        context: &mut ArrayContext<'_>,
        args: &[Value],
    ) -> Result<Value, ArrayError> {
        Self::check_arity_range("slice", args, 2, 3)?;
        let array = Self::array_argument("slice", args[0])?;
        let start = Self::index_argument(args[1])?;
        let pointer = array.as_obj().cast::<ObjArray>();
        // SAFETY: `array_argument` verified this value is a live ObjArray.
        let len = i64::from(unsafe { (*pointer).len });
        let end = match args.get(2) {
            Some(value) => Self::index_argument(*value)?,
            None => len,
        };
        let normalize = |index: i64| {
            let normalized = if index < 0 { len + index } else { index };
            normalized.clamp(0, len)
        };
        let start = normalize(start);
        let end = normalize(end);
        if start >= end {
            return context.new_array(&[]);
        }
        // SAFETY: `start <= end <= len` and `data` owns `len` initialized
        // Value slots.
        let values = unsafe {
            let data = (*pointer).data;
            core::slice::from_raw_parts(data.add(start as usize), (end - start) as usize).to_vec()
        };
        context.new_array(&values)
    }

    pub fn copy(
        &self,
        context: &mut ArrayContext<'_>,
        args: &[Value],
    ) -> Result<Value, ArrayError> {
        Self::check_arity("copy", args, 1)?;
        let array = Self::array_argument("copy", args[0])?;
        let pointer = array.as_obj().cast::<ObjArray>();
        // SAFETY: `array_argument` verified this value is a live ObjArray.
        let values = array_values(pointer);
        context.new_array(&values)
    }

    pub fn clear(&self, args: &[Value]) -> Result<Value, ArrayError> {
        Self::check_arity("clear", args, 1)?;
        let array = Self::array_argument("clear", args[0])?;
        let pointer = array.as_obj().cast::<ObjArray>();
        ensure_mutable(pointer)?;
        // SAFETY: `array_argument` verified this value is a live ObjArray.
        unsafe {
            let array = &mut *pointer;
            if !array.data.is_null() {
                for index in 0..array.len as usize {
                    *array.data.add(index) = Value::NIL;
                }
            }
            array.len = 0;
            array.version = array.version.wrapping_add(1);
        }
        Ok(Value::NIL)
    }

    pub fn concat(
        &self,
        context: &mut ArrayContext<'_>,
        args: &[Value],
    ) -> Result<Value, ArrayError> {
        Self::check_arity("concat", args, 2)?;
        let left = Self::array_argument("concat", args[0])?;
        let right = Self::array_argument("concat", args[1])?;
        let mut values = array_values(left.as_obj().cast::<ObjArray>());
        values.extend(array_values(right.as_obj().cast::<ObjArray>()));
        context.new_array(&values)
    }
}

fn normalize_index(len: i64, index: i64) -> i64 {
    if index < 0 {
        len.saturating_add(index)
    } else {
        index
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

fn ensure_capacity(
    pointer: *mut ObjArray,
    needed: u32,
    alloc: &mut GcAllocator,
) -> Result<(), ArrayError> {
    // SAFETY: Caller passes a live ObjArray; its fields were initialized by the
    // array constructor.
    let (capacity, data) = unsafe {
        let array = &*pointer;
        (array.capacity, array.data)
    };
    if needed <= capacity {
        return Ok(());
    }
    let mut new_capacity = capacity.max(4);
    while new_capacity < needed {
        new_capacity = new_capacity.checked_mul(2).ok_or_else(ArrayError::oom)?;
    }
    let old_bytes = (capacity as usize)
        .checked_mul(size_of::<Value>())
        .ok_or_else(ArrayError::oom)?;
    let new_bytes = (new_capacity as usize)
        .checked_mul(size_of::<Value>())
        .ok_or_else(ArrayError::oom)?;
    // SAFETY: `data` was allocated by `alloc` with `old_bytes`, matching the
    // array's recorded capacity.
    let Some(raw) = (unsafe { alloc.realloc_bytes(data.cast::<u8>(), old_bytes, new_bytes) })
    else {
        return Err(ArrayError::oom());
    };
    let new_data = raw.as_ptr().cast::<Value>();
    for offset in capacity..new_capacity {
        // SAFETY: `offset < new_capacity` and `new_data` owns that many slots.
        unsafe { new_data.add(offset as usize).write(Value::NIL) };
    }
    // SAFETY: `pointer` refers to the live ObjArray updated by this growth.
    unsafe {
        let array = &mut *pointer;
        array.data = new_data;
        array.capacity = new_capacity;
    }
    Ok(())
}
