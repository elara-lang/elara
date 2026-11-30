use core::mem::size_of;
use core::ptr::NonNull;
use std::io::Write;

use crate::gc::GcAllocator;
use crate::status::ElaraStatus;
use crate::types::runtime::{value_enum_name, value_struct_name};
use crate::value::{
    GcHeader, InternPool, MetamethodError, ObjBoxedI64, ObjString, ObjType, Value,
    tostring_metamethod, val_from_i64,
};

use super::error::RaisedError;
use super::module::ELARA_CAP_STDIO;

mod conversions;
mod native;
mod registry;

pub(crate) use conversions::{parse_float_text, parse_int_text};
pub(crate) use native::PRELUDE_IMPORT_KEY;
pub use registry::{
    PRELUDE_ENTRIES, PRELUDE_NAMES, PreludeBinding, PreludeEntry, PreludeEntryKind, PreludeRegistry,
};

pub struct PreludeContext<'a> {
    pub alloc: &'a mut GcAllocator,
    pub all_objects: &'a mut *mut GcHeader,
    pub pool: &'a mut InternPool,
    pub gc_color: u8,
}

impl<'a> PreludeContext<'a> {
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

pub type PreludeInvoker<'a> = dyn FnMut(Value, &[Value]) -> Result<Value, RaisedError> + 'a;

#[derive(Debug, Default)]
pub struct PreludeRuntime;

impl PreludeRuntime {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    pub fn type_of(
        &self,
        context: &mut PreludeContext<'_>,
        args: &[Value],
    ) -> Result<Value, RaisedError> {
        let [value] = args else {
            return Err(arity_error("type expects 1 argument"));
        };
        context.string_value(&canonical_type_name(*value))
    }

    pub fn tostring(
        &self,
        context: &mut PreludeContext<'_>,
        args: &[Value],
        invoke: &mut PreludeInvoker<'_>,
    ) -> Result<Value, RaisedError> {
        let [value] = args else {
            return Err(arity_error("tostring expects 1 argument"));
        };
        self.format_value(context, *value, invoke)
    }

    pub fn to_bool(&self, args: &[Value]) -> Result<Value, RaisedError> {
        let [value] = args else {
            return Err(arity_error("bool expects 1 argument"));
        };
        Ok(Value::from_bool(value.is_truthy()))
    }

    pub fn print(
        &self,
        context: &mut PreludeContext<'_>,
        args: &[Value],
        capabilities: u32,
        invoke: &mut PreludeInvoker<'_>,
    ) -> Result<Value, RaisedError> {
        let stdout = std::io::stdout();
        let mut output = stdout.lock();
        self.print_to(context, args, capabilities, &mut output, invoke)
    }

    pub fn print_to(
        &self,
        context: &mut PreludeContext<'_>,
        args: &[Value],
        capabilities: u32,
        writer: &mut dyn Write,
        invoke: &mut PreludeInvoker<'_>,
    ) -> Result<Value, RaisedError> {
        if capabilities & ELARA_CAP_STDIO == 0 {
            return Err(RaisedError::runtime(
                "print is disabled by sandbox capabilities",
                Value::NIL,
            ));
        }
        let mut output = String::new();
        for (index, value) in args.iter().enumerate() {
            if index > 0 {
                output.push('\t');
            }
            let rendered = self.format_value(context, *value, invoke)?;
            // SAFETY: `format_value` always returns an ObjType::String value.
            let bytes = unsafe { (*rendered.as_obj().cast::<ObjString>()).as_bytes() };
            output.push_str(&String::from_utf8_lossy(bytes));
        }
        output.push('\n');
        writer
            .write_all(output.as_bytes())
            .map_err(|error| RaisedError::runtime(format!("print failed: {error}"), Value::NIL))?;
        Ok(Value::NIL)
    }

    fn format_value(
        &self,
        context: &mut PreludeContext<'_>,
        value: Value,
        invoke: &mut PreludeInvoker<'_>,
    ) -> Result<Value, RaisedError> {
        let result = {
            let mut bridge = |callee: Value, args: &[Value]| -> Result<Value, MetamethodError> {
                invoke(callee, args).map_err(|error| MetamethodError {
                    status: error.status,
                    message: error.message,
                })
            };
            tostring_metamethod(value, &mut bridge)
        };
        match result {
            Ok(Some(rendered)) => return Ok(rendered),
            Ok(None) => {}
            Err(error) => {
                return Err(RaisedError::at(error.status, error.message, Value::NIL));
            }
        }
        self.format_basic(context, value)
    }

    pub(crate) fn format_basic(
        &self,
        context: &mut PreludeContext<'_>,
        value: Value,
    ) -> Result<Value, RaisedError> {
        if value.is_nil() {
            return context.string_value("nil");
        }
        if value.is_bool() {
            return context.string_value(if value.as_bool() { "true" } else { "false" });
        }
        if let Some(integer) = value.to_i64() {
            return context.string_value(&integer.to_string());
        }
        if value.is_float() {
            let number = value.as_f64();
            let rendered = if number.is_nan() {
                "nan".to_string()
            } else if number == f64::INFINITY {
                "inf".to_string()
            } else if number == f64::NEG_INFINITY {
                "-inf".to_string()
            } else {
                number.to_string()
            };
            return context.string_value(&rendered);
        }
        if value.is_obj_type(ObjType::String) {
            return Ok(value);
        }
        if value.is_lightud() || value.is_obj_type(ObjType::Userdata) {
            return context.string_value("<userdata>");
        }
        if !value.is_obj() {
            return context.string_value("<userdata>");
        }
        let rendered = match value.obj_type() {
            Some(ObjType::Tuple) => "<tuple>".to_string(),
            Some(ObjType::Array) => "<array>".to_string(),
            Some(ObjType::Table) => "<table>".to_string(),
            Some(ObjType::Closure | ObjType::NativeFn) => "<function>".to_string(),
            Some(ObjType::Fiber) => "<fiber>".to_string(),
            Some(ObjType::Struct) => match value_struct_name(value) {
                Some(name) => format!("<struct {name}>"),
                None => "<struct>".to_string(),
            },
            Some(ObjType::Enum) => match value_enum_name(value) {
                Some(name) => format!("<enum {name}>"),
                None => "<enum>".to_string(),
            },
            _ => "<userdata>".to_string(),
        };
        context.string_value(&rendered)
    }
}

pub(crate) fn canonical_type_name(value: Value) -> String {
    if value.is_nil() {
        return "nil".to_string();
    }
    if value.is_bool() {
        return "bool".to_string();
    }
    if value.is_int() {
        return "int".to_string();
    }
    if value.is_float() {
        return "float".to_string();
    }
    if value.is_lightud() {
        return "userdata".to_string();
    }
    if !value.is_obj() {
        return "unknown".to_string();
    }
    match value.obj_type() {
        Some(ObjType::String) => "string".to_string(),
        Some(ObjType::Array) => "array".to_string(),
        Some(ObjType::Table) => "table".to_string(),
        Some(ObjType::Tuple) => "tuple".to_string(),
        Some(ObjType::Closure | ObjType::NativeFn) => "function".to_string(),
        Some(ObjType::Fiber) => "fiber".to_string(),
        Some(ObjType::Userdata) => "userdata".to_string(),
        Some(ObjType::Struct) => value_struct_name(value).unwrap_or_else(|| "struct".to_string()),
        Some(ObjType::Enum) => value_enum_name(value).unwrap_or_else(|| "enum".to_string()),
        Some(ObjType::BoxedI64) => "int".to_string(),
        _ => "unknown".to_string(),
    }
}

pub(super) fn arity_error(message: &str) -> RaisedError {
    RaisedError::runtime(message, Value::NIL)
}

fn oom_error() -> RaisedError {
    RaisedError::at(ElaraStatus::ErrOom, "Out of memory", Value::NIL)
}

fn allocate_boxed_i64(
    alloc: &mut GcAllocator,
    all_objects: &mut *mut GcHeader,
    gc_color: u8,
    value: i64,
) -> Option<NonNull<GcHeader>> {
    let raw = alloc.alloc_bytes(size_of::<ObjBoxedI64>())?;
    let pointer = raw.as_ptr().cast::<ObjBoxedI64>();
    // SAFETY: `raw` is an aligned allocation of `size_of::<ObjBoxedI64>()`
    // bytes; linking it prepends a freshly initialized object to `all_objects`.
    unsafe {
        pointer.write(ObjBoxedI64::new(value, gc_color));
        (*pointer).header.next = *all_objects;
        *all_objects = pointer.cast::<GcHeader>();
        Some(NonNull::new_unchecked(pointer.cast::<GcHeader>()))
    }
}

impl<'a> PreludeContext<'a> {
    fn string_value(&mut self, text: &str) -> Result<Value, RaisedError> {
        let alloc = &mut *self.alloc;
        let all_objects = &mut *self.all_objects;
        let Some(string) =
            self.pool
                .intern_always(alloc, all_objects, self.gc_color, text.as_bytes())
        else {
            return Err(oom_error());
        };
        Ok(Value::from_obj(string.cast::<GcHeader>(), ObjType::String))
    }

    pub(super) fn int_value(&mut self, value: i64) -> Result<Value, RaisedError> {
        let alloc = &mut *self.alloc;
        let all_objects = &mut *self.all_objects;
        let gc_color = self.gc_color;
        val_from_i64(value, || {
            allocate_boxed_i64(alloc, all_objects, gc_color, value)
        })
        .ok_or_else(oom_error)
    }
}
