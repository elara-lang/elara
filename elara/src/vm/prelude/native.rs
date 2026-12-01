use std::io::Write;

use crate::status::ElaraStatus;
use crate::stdlib::bit::{BitContext, BitError, BitModule};
use crate::stdlib::gc::{GcContext, GcError, GcModule};
use crate::stdlib::table::TableModule;
use crate::value::{GcHeader, ObjString, ObjType, Value};
use crate::vm::runtime::NativeFiberState;
use crate::vm::{
    ELARA_CAP_STDIO, FiberStatus, ObjClosure, ObjFiber, RaisedError, Vm, is_catchable_status,
};

use super::{PreludeContext, PreludeRuntime, canonical_type_name};

pub(crate) const PRELUDE_IMPORT_KEY: &str = "\u{1f}prelude";

const FN_PRINT: usize = 0;
const FN_ASSERT: usize = 1;
const FN_PANIC: usize = 2;
const FN_TOSTRING: usize = 3;
const FN_TYPE: usize = 4;
const FN_BOOL: usize = 5;
const FN_INT: usize = 6;
const FN_FLOAT: usize = 7;
const FN_TONUMBER: usize = 8;
const TABLE_SET_METATABLE: usize = 9;
const TABLE_GET_METATABLE: usize = 10;
const TABLE_FREEZE: usize = 11;
const TABLE_IS_FROZEN: usize = 12;
const FIBER_CREATE: usize = 13;
const FIBER_RESUME: usize = 14;
const FIBER_STATUS: usize = 15;
const BIT_BAND: usize = 16;
const BIT_BOR: usize = 17;
const BIT_BXOR: usize = 18;
const BIT_BNOT: usize = 19;
const BIT_SHL: usize = 20;
const BIT_SHR: usize = 21;
const BIT_USHR: usize = 22;
const BIT_ROL: usize = 23;
const BIT_ROR: usize = 24;
const BIT_SWAP_BYTES: usize = 25;
const BIT_COUNT_ONES: usize = 26;
const BIT_LEADING_ZEROS: usize = 27;
const BIT_TRAILING_ZEROS: usize = 28;
const GC_COLLECT: usize = 29;
const GC_STEP: usize = 30;
const GC_BYTES_USED: usize = 31;
const GC_PAUSE_BUDGET: usize = 32;
const GC_SET_PAUSE_BUDGET: usize = 33;

fn native_error(error: crate::stdlib::table::TableError) -> RaisedError {
    RaisedError::at(error.status, error.message, Value::NIL)
}

fn bit_error(error: BitError) -> RaisedError {
    RaisedError::at(error.status, error.message, Value::NIL)
}

fn gc_error(error: GcError) -> RaisedError {
    RaisedError::at(error.status, error.message, Value::NIL)
}

fn bit_native(vm: &mut Vm<'_>, args: &[Value], data: usize) -> Result<Value, RaisedError> {
    let module = BitModule::new();
    let mut context = BitContext::new(
        &mut *vm.alloc,
        &mut *vm.all_objects,
        &mut *vm.pool,
        vm.gc_color,
    );
    let result = match data {
        BIT_BAND => module.band(&mut context, args),
        BIT_BOR => module.bor(&mut context, args),
        BIT_BXOR => module.bxor(&mut context, args),
        BIT_BNOT => module.bnot(&mut context, args),
        BIT_SHL => module.shl(&mut context, args),
        BIT_SHR => module.shr(&mut context, args),
        BIT_USHR => module.ushr(&mut context, args),
        BIT_ROL => module.rol(&mut context, args),
        BIT_ROR => module.ror(&mut context, args),
        BIT_SWAP_BYTES => module.swap_bytes(&mut context, args),
        BIT_COUNT_ONES => module.count_ones(&mut context, args),
        BIT_LEADING_ZEROS => module.leading_zeros(&mut context, args),
        BIT_TRAILING_ZEROS => module.trailing_zeros(&mut context, args),
        _ => unreachable!(),
    };
    result.map_err(bit_error)
}

fn gc_native(vm: &mut Vm<'_>, args: &[Value], data: usize) -> Result<Value, RaisedError> {
    let module = GcModule::new();
    let roots = vm.gc_root_values();
    let mut context = GcContext::new(
        &mut *vm.alloc,
        &mut *vm.all_objects,
        &mut *vm.pool,
        vm.gc_color,
    );
    context.roots = roots;
    let result = match data {
        GC_COLLECT => module.collect(&mut context, args),
        GC_STEP => module.step(&mut context, args),
        GC_BYTES_USED => module.bytes_used(&mut context, args),
        GC_PAUSE_BUDGET => module.pause_budget(&context, args),
        GC_SET_PAUSE_BUDGET => module.set_pause_budget(&mut context, args),
        _ => unreachable!(),
    };
    result.map_err(gc_error)
}

fn prelude_native(vm: &mut Vm<'_>, args: &[Value], data: usize) -> Result<Value, RaisedError> {
    match data {
        FN_PRINT => print_native(vm, args),
        FN_ASSERT => assert_native(vm, args),
        FN_PANIC => match args {
            [payload] => Err(RaisedError::payload(*payload)),
            _ => Err(RaisedError::runtime("panic expects 1 argument", Value::NIL)),
        },
        FN_TOSTRING => match args {
            [value] => vm.format_value(*value),
            _ => Err(RaisedError::runtime(
                "tostring expects 1 argument",
                Value::NIL,
            )),
        },
        FN_TYPE => match args {
            [value] => vm.new_string(canonical_type_name(*value).as_bytes()),
            _ => Err(RaisedError::runtime("type expects 1 argument", Value::NIL)),
        },
        FN_BOOL => PreludeRuntime::new().to_bool(args),
        FN_INT => {
            let mut context = PreludeContext::new(
                &mut *vm.alloc,
                &mut *vm.all_objects,
                &mut *vm.pool,
                vm.gc_color,
            );
            PreludeRuntime::new().int(&mut context, args)
        }
        FN_FLOAT => PreludeRuntime::new().float(args),
        FN_TONUMBER => {
            let mut context = PreludeContext::new(
                &mut *vm.alloc,
                &mut *vm.all_objects,
                &mut *vm.pool,
                vm.gc_color,
            );
            PreludeRuntime::new().tonumber(&mut context, args)
        }
        TABLE_SET_METATABLE => TableModule::new().set_metatable(args).map_err(native_error),
        TABLE_GET_METATABLE => TableModule::new().get_metatable(args).map_err(native_error),
        TABLE_FREEZE => TableModule::new().freeze(args).map_err(native_error),
        TABLE_IS_FROZEN => TableModule::new().is_frozen(args).map_err(native_error),
        FIBER_CREATE => fiber_create(vm, args),
        FIBER_RESUME => fiber_resume(vm, args),
        FIBER_STATUS => fiber_status(vm, args),
        BIT_BAND..=BIT_TRAILING_ZEROS => bit_native(vm, args, data),
        GC_COLLECT..=GC_SET_PAUSE_BUDGET => gc_native(vm, args, data),
        _ => Err(RaisedError::runtime("Unknown prelude native", Value::NIL)),
    }
}

fn oom() -> RaisedError {
    RaisedError::at(ElaraStatus::ErrOom, "Out of memory", Value::NIL)
}

fn fiber_create(vm: &mut Vm<'_>, args: &[Value]) -> Result<Value, RaisedError> {
    if args.len() != 1 {
        return Err(RaisedError::runtime(
            "fiber.create expects 1 argument",
            Value::NIL,
        ));
    }
    let callable = args[0];
    if !callable.is_obj_type(ObjType::Closure) && !callable.is_obj_type(ObjType::NativeFn) {
        return Err(RaisedError::runtime(
            "fiber.create expects a function",
            Value::NIL,
        ));
    }
    let fixed_params = if callable.is_obj_type(ObjType::Closure) {
        let closure = callable.as_obj().cast::<ObjClosure>();
        // SAFETY: The value tag was verified as ObjType::Closure.
        let proto = unsafe { (*closure).proto };
        if proto.is_null() {
            0
        } else {
            // SAFETY: `proto` is a live ObjProto owned by the closure.
            unsafe { (*proto).num_params }
        }
    } else {
        0
    };
    if fixed_params > 1 {
        return Err(RaisedError::runtime(
            "fiber function must take zero or one parameter",
            Value::NIL,
        ));
    }
    let fiber = ObjFiber::new(&mut *vm.alloc, &mut *vm.all_objects, vm.gc_color).ok_or_else(oom)?;
    let pointer = fiber.as_ptr();
    // SAFETY: `pointer` is a freshly allocated live ObjFiber.
    unsafe {
        (*pointer).status = FiberStatus::Suspended;
    }
    vm.native_fibers.insert(
        pointer as usize,
        NativeFiberState {
            callable,
            suspended: None,
            fixed_params,
        },
    );
    Ok(Value::from_obj(fiber.cast::<GcHeader>(), ObjType::Fiber))
}

fn fiber_status(vm: &mut Vm<'_>, args: &[Value]) -> Result<Value, RaisedError> {
    if args.len() != 1 {
        return Err(RaisedError::runtime(
            "fiber.status expects 1 argument",
            Value::NIL,
        ));
    }
    if !args[0].is_obj_type(ObjType::Fiber) {
        return Err(RaisedError::runtime(
            "fiber.status expects a fiber",
            Value::NIL,
        ));
    }
    let pointer = args[0].as_obj().cast::<ObjFiber>();
    // SAFETY: The value tag was verified as ObjType::Fiber.
    let status = unsafe { (*pointer).status };
    let name = match status {
        FiberStatus::Suspended => "suspended",
        FiberStatus::Running => "running",
        FiberStatus::Normal => "normal",
        FiberStatus::Dead => "dead",
    };
    vm.new_string(name.as_bytes())
}

fn fiber_resume(vm: &mut Vm<'_>, args: &[Value]) -> Result<Value, RaisedError> {
    if args.is_empty() || args.len() > 2 {
        return Err(RaisedError::runtime(
            "fiber.resume expects 1 or 2 arguments",
            Value::NIL,
        ));
    }
    if !args[0].is_obj_type(ObjType::Fiber) {
        return Err(RaisedError::runtime(
            "fiber.resume expects a fiber",
            Value::NIL,
        ));
    }
    let pointer = args[0].as_obj().cast::<ObjFiber>();
    // SAFETY: The value tag was verified as ObjType::Fiber.
    let status = unsafe { (*pointer).status };
    if status != FiberStatus::Suspended {
        return Err(RaisedError::runtime(
            "Cannot resume non-suspended fiber",
            Value::NIL,
        ));
    }
    let key = pointer as usize;
    let Some(mut state) = vm.native_fibers.remove(&key) else {
        return Err(RaisedError::runtime(
            "Cannot resume non-suspended fiber",
            Value::NIL,
        ));
    };
    let resume_value = args.get(1).copied().unwrap_or(Value::NIL);
    // SAFETY: `pointer` is a live ObjFiber.
    unsafe {
        (*pointer).status = FiberStatus::Running;
    }
    let previous_boundary = vm.fiber_boundary_depth;
    vm.fiber_boundary_depth = Some(vm.frames.len());
    let outcome = if let Some(suspended) = state.suspended.take() {
        vm.resume_suspended(
            suspended,
            if state.fixed_params == 0 {
                Value::NIL
            } else {
                resume_value
            },
        )
    } else if state.fixed_params == 0 {
        vm.call_value(state.callable, &[])
    } else {
        vm.call_value(state.callable, std::slice::from_ref(&resume_value))
    };
    vm.fiber_boundary_depth = previous_boundary;
    match outcome {
        Ok(value) => {
            // SAFETY: `pointer` is a live ObjFiber.
            unsafe {
                (*pointer).status = FiberStatus::Dead;
            }
            vm.new_tuple(&[Value::TRUE, value])
        }
        Err(error) if error.status == ElaraStatus::Yield => {
            let Some(suspended) = vm.suspended_execution.take() else {
                // SAFETY: `pointer` is a live ObjFiber.
                unsafe {
                    (*pointer).status = FiberStatus::Dead;
                }
                return Err(RaisedError::runtime(
                    "Fiber yielded across nested call",
                    Value::NIL,
                ));
            };
            state.suspended = Some(suspended);
            vm.native_fibers.insert(key, state);
            // SAFETY: `pointer` is a live ObjFiber.
            unsafe {
                (*pointer).status = FiberStatus::Suspended;
            }
            vm.new_tuple(&[Value::TRUE, error.payload])
        }
        Err(error) if is_catchable_status(error.status) => {
            // SAFETY: `pointer` is a live ObjFiber.
            unsafe {
                (*pointer).status = FiberStatus::Dead;
            }
            let payload = if error.payload.is_nil() {
                vm.new_string(error.message.as_bytes())?
            } else {
                error.payload
            };
            vm.new_tuple(&[Value::FALSE, payload])
        }
        Err(error) => {
            // SAFETY: `pointer` is a live ObjFiber.
            unsafe {
                (*pointer).status = FiberStatus::Dead;
            }
            Err(error)
        }
    }
}

fn print_native(vm: &mut Vm<'_>, args: &[Value]) -> Result<Value, RaisedError> {
    let capabilities = vm.module_cache.capabilities();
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
        let rendered = vm.format_value(*value)?;
        // SAFETY: `format_value` returns a string value.
        let bytes = unsafe { (*rendered.as_obj().cast::<ObjString>()).as_bytes() };
        output.push_str(&String::from_utf8_lossy(bytes));
    }
    output.push('\n');
    let stdout = std::io::stdout();
    let mut lock = stdout.lock();
    lock.write_all(output.as_bytes())
        .map_err(|error| RaisedError::runtime(format!("print failed: {error}"), Value::NIL))?;
    Ok(Value::NIL)
}

fn assert_native(vm: &mut Vm<'_>, args: &[Value]) -> Result<Value, RaisedError> {
    match args {
        [condition] => {
            if condition.is_truthy() {
                Ok(*condition)
            } else {
                let message = vm.new_string(b"Assertion failed")?;
                Err(RaisedError::payload(message))
            }
        }
        [condition, message] => {
            if condition.is_truthy() {
                Ok(*condition)
            } else {
                Err(RaisedError::payload(*message))
            }
        }
        _ => Err(RaisedError::runtime(
            "assert expects 1 or 2 arguments",
            Value::NIL,
        )),
    }
}

impl Vm<'_> {
    pub(crate) fn format_value(&mut self, value: Value) -> Result<Value, RaisedError> {
        if let Some(metamethod) = crate::value::metamethods::lookup_metamethod(value, "__tostring")
        {
            let rendered = self.call_value(metamethod, &[value])?;
            if !rendered.is_obj_type(ObjType::String) {
                return Err(RaisedError::runtime(
                    "__tostring must return a string",
                    Value::NIL,
                ));
            }
            return Ok(rendered);
        }
        let mut context = PreludeContext::new(
            &mut *self.alloc,
            &mut *self.all_objects,
            &mut *self.pool,
            self.gc_color,
        );
        PreludeRuntime::new().format_basic(&mut context, value)
    }

    pub(crate) fn prelude_module(&mut self) -> Result<Value, RaisedError> {
        let entries = [
            ("print", FN_PRINT),
            ("assert", FN_ASSERT),
            ("panic", FN_PANIC),
            ("tostring", FN_TOSTRING),
            ("type", FN_TYPE),
            ("bool", FN_BOOL),
            ("int", FN_INT),
            ("float", FN_FLOAT),
            ("tonumber", FN_TONUMBER),
        ];
        let mut values = Vec::new();
        for (name, id) in entries {
            let function = self.new_native(name, prelude_native, id)?;
            let key = self.new_string(name.as_bytes())?;
            values.push((key, function));
        }
        let table_functions = [
            ("set_metatable", TABLE_SET_METATABLE),
            ("get_metatable", TABLE_GET_METATABLE),
            ("freeze", TABLE_FREEZE),
            ("is_frozen", TABLE_IS_FROZEN),
        ];
        let mut table_entries = Vec::new();
        for (name, id) in table_functions {
            let function = self.new_native(&format!("table.{name}"), prelude_native, id)?;
            let key = self.new_string(name.as_bytes())?;
            table_entries.push((key, function));
        }
        let table_module = self.new_table(&table_entries)?;
        values.push((self.new_string(b"table")?, table_module));
        let fiber_functions = [
            ("create", FIBER_CREATE),
            ("resume", FIBER_RESUME),
            ("status", FIBER_STATUS),
        ];
        let mut fiber_entries = Vec::new();
        for (name, id) in fiber_functions {
            let function = self.new_native(&format!("fiber.{name}"), prelude_native, id)?;
            let key = self.new_string(name.as_bytes())?;
            fiber_entries.push((key, function));
        }
        let fiber_module = self.new_table(&fiber_entries)?;
        values.push((self.new_string(b"fiber")?, fiber_module));
        let bit_functions = [
            ("band", BIT_BAND),
            ("bor", BIT_BOR),
            ("bxor", BIT_BXOR),
            ("bnot", BIT_BNOT),
            ("shl", BIT_SHL),
            ("shr", BIT_SHR),
            ("ushr", BIT_USHR),
            ("rol", BIT_ROL),
            ("ror", BIT_ROR),
            ("swap_bytes", BIT_SWAP_BYTES),
            ("count_ones", BIT_COUNT_ONES),
            ("leading_zeros", BIT_LEADING_ZEROS),
            ("trailing_zeros", BIT_TRAILING_ZEROS),
        ];
        let mut bit_entries = Vec::new();
        for (name, id) in bit_functions {
            let function = self.new_native(&format!("bit.{name}"), prelude_native, id)?;
            let key = self.new_string(name.as_bytes())?;
            bit_entries.push((key, function));
        }
        let bit_module = self.new_table(&bit_entries)?;
        values.push((self.new_string(b"bit")?, bit_module));
        let gc_functions = [
            ("collect", GC_COLLECT),
            ("step", GC_STEP),
            ("bytes_used", GC_BYTES_USED),
            ("pause_budget", GC_PAUSE_BUDGET),
            ("set_pause_budget", GC_SET_PAUSE_BUDGET),
        ];
        let mut gc_entries = Vec::new();
        for (name, id) in gc_functions {
            let function = self.new_native(&format!("gc.{name}"), prelude_native, id)?;
            let key = self.new_string(name.as_bytes())?;
            gc_entries.push((key, function));
        }
        let gc_module = self.new_table(&gc_entries)?;
        values.push((self.new_string(b"gc")?, gc_module));
        for module in ["math", "string", "array", "sys"] {
            let empty = self.new_table(&[])?;
            values.push((self.new_string(module.as_bytes())?, empty));
        }
        self.new_table(&values)
    }
}
