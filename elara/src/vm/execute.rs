use core::ptr::NonNull;

use crate::ast::{BinaryOp, UnaryOp};
use crate::compiler::{
    Instruction, OP_ADD, OP_ADDI, OP_ARRAYSPREAD, OP_BAND, OP_BNOT, OP_BOR, OP_BXOR, OP_CALL,
    OP_CALL_ARR, OP_CHECKTYPE, OP_CLOSE, OP_CLOSURE, OP_COALESCE, OP_CONCAT_N, OP_DIV, OP_EQ,
    OP_EQI, OP_FORIN, OP_FORLOOP, OP_FORPREP, OP_GETFIELD, OP_GETI, OP_GETTAB, OP_GETTAG,
    OP_GETUPVAL, OP_IMPORT, OP_IN, OP_ISTYPE, OP_JMP, OP_LE, OP_LEI, OP_LEN, OP_LOADBOOL, OP_LOADI,
    OP_LOADK, OP_LOADNIL, OP_LT, OP_LTI, OP_MOD, OP_MOVE, OP_MUL, OP_NEWARRAY, OP_NEWENUM,
    OP_NEWSTRUCT, OP_NEWTABLE, OP_NEWTUPLE, OP_NOP, OP_NOT, OP_PCALL, OP_PCALL_ARR, OP_POW,
    OP_RETURN, OP_SELF, OP_SETFIELD, OP_SETI, OP_SETLIST, OP_SETTAB, OP_SETUPVAL, OP_SHL, OP_SHR,
    OP_SUB, OP_TAILCALL, OP_TAILCALL_ARR, OP_TEST, OP_TESTSET, OP_UNM, OP_VARARG, OP_YIELD,
    ObjProto,
};
use crate::gc::gc_barrier_forward;
use crate::status::ElaraStatus;
use crate::types::check_type;
use crate::value::{
    GcHeader, ObjArray, ObjEnum, ObjEnumType, ObjString, ObjStruct, ObjStructType, ObjTuple,
    ObjType, Value, array_set,
};

use super::fiber::ELARA_MAX_CALL_DEPTH;
use super::loops::LoopStep;
use super::runtime::{ActiveFrame, ObjClosure, ObjNativeFn, Vm};
use super::type_ops::{type_mismatch_message, type_ref_from_value};
use super::{RaisedError, is_catchable_status};

const REGISTER_ERROR: &str = "Register out of bounds";

enum RunOutcome {
    Return(Value),
    TailCall { callee: Value, args: Vec<Value> },
}

fn reg(regs: &[Value], index: u8) -> Result<Value, RaisedError> {
    regs.get(index as usize)
        .copied()
        .ok_or_else(|| RaisedError::runtime(REGISTER_ERROR, Value::NIL))
}

fn set_reg(regs: &mut [Value], index: u8, value: Value) -> Result<(), RaisedError> {
    let Some(slot) = regs.get_mut(index as usize) else {
        return Err(RaisedError::runtime(REGISTER_ERROR, Value::NIL));
    };
    *slot = value;
    Ok(())
}

fn constant(proto: *mut ObjProto, index: u16) -> Result<Value, RaisedError> {
    // SAFETY: Callers pass a live ObjProto pointer.
    let count = unsafe { (*proto).const_count };
    if index >= count {
        return Err(RaisedError::runtime(
            "Constant index out of bounds",
            Value::NIL,
        ));
    }
    // SAFETY: `index < const_count`; `constants` owns `const_count` Values.
    let pointer = unsafe { (*proto).constants.add(index as usize) };
    Ok(unsafe { *pointer })
}

fn rk_value(proto: *mut ObjProto, regs: &[Value], operand: u8) -> Result<Value, RaisedError> {
    if operand & 0x80 != 0 {
        constant(proto, u16::from(operand & 0x7F))
    } else {
        reg(regs, operand)
    }
}

fn trailing_jump(
    code: *const Instruction,
    pc: usize,
    code_count: usize,
) -> Result<Instruction, RaisedError> {
    if pc + 1 >= code_count {
        return Err(RaisedError::runtime(
            "Conditional opcode must be followed by OP_JMP",
            Value::NIL,
        ));
    }
    // SAFETY: `pc + 1 < code_count` and code owns that many instructions.
    let jump = unsafe { *code.add(pc + 1) };
    if jump.opcode_raw() != OP_JMP {
        return Err(RaisedError::runtime(
            "Conditional opcode must be followed by OP_JMP",
            Value::NIL,
        ));
    }
    Ok(jump)
}

fn fused_target(
    pc: usize,
    jump: Instruction,
    taken: bool,
    code_count: usize,
) -> Result<usize, RaisedError> {
    let target = if taken {
        pc as i64 + 2 + i64::from(jump.sj())
    } else {
        pc as i64 + 2
    };
    if target < 0 || target >= code_count as i64 {
        return Err(RaisedError::runtime(
            "Jump target out of bounds",
            Value::NIL,
        ));
    }
    Ok(target as usize)
}

fn key_bytes(value: Value) -> Result<Vec<u8>, RaisedError> {
    if !value.is_obj_type(ObjType::String) {
        return Err(RaisedError::runtime(
            format!("Field key must be a string, got {:?}", value.obj_type()),
            Value::NIL,
        ));
    }
    // SAFETY: The value tag was verified as ObjType::String.
    Ok(unsafe { (*value.as_obj().cast::<ObjString>()).as_bytes().to_vec() })
}

fn array_values(value: Value) -> Result<Vec<Value>, RaisedError> {
    if !value.is_obj_type(ObjType::Array) {
        return Err(RaisedError::runtime(
            "Spread value must be an array",
            Value::NIL,
        ));
    }
    // SAFETY: The value tag was verified as ObjType::Array.
    let array = unsafe { &*value.as_obj().cast::<ObjArray>() };
    if array.data.is_null() || array.len == 0 {
        return Ok(Vec::new());
    }
    // SAFETY: `data` owns `len` initialized Value slots.
    Ok(unsafe { core::slice::from_raw_parts(array.data, array.len as usize).to_vec() })
}

fn resolve_call_args(
    regs: &[Value],
    base: u8,
    b: u8,
    open_top: usize,
) -> Result<Vec<Value>, RaisedError> {
    if b == 0 {
        let start = base as usize + 1;
        if open_top < start {
            return Err(RaisedError::runtime(
                "Invalid open-top call window",
                Value::NIL,
            ));
        }
        let mut args = Vec::with_capacity(open_top - start);
        for index in start..open_top {
            let register = u8::try_from(index)
                .map_err(|_| RaisedError::runtime("Register out of bounds", Value::NIL))?;
            args.push(reg(regs, register)?);
        }
        return Ok(args);
    }
    let count = b as usize - 1;
    let mut args = Vec::with_capacity(count);
    for index in 0..count {
        let register = base
            .checked_add(1 + index as u8)
            .ok_or_else(|| RaisedError::runtime("Register out of bounds", Value::NIL))?;
        args.push(reg(regs, register)?);
    }
    Ok(args)
}

impl<'a> Vm<'a> {
    #[must_use]
    pub fn capture_trace_frames(&self) -> Vec<crate::vm::CapturedTraceFrame> {
        let mut frames = Vec::with_capacity(self.frames.len());
        for frame in &self.frames {
            let proto = if frame.closure.is_null() {
                core::ptr::null_mut()
            } else {
                // SAFETY: Active frames own a live closure and prototype.
                unsafe { (*frame.closure).proto }
            };
            let source_name = if proto.is_null() {
                core::ptr::null_mut()
            } else {
                // SAFETY: `proto` is a live ObjProto.
                unsafe { (*proto).source_name }
            };
            let fn_name = if proto.is_null() {
                b"<anonymous>".to_vec()
            } else {
                // SAFETY: `proto` is a live ObjProto.
                let name = unsafe { (*proto).name };
                if name.is_null() {
                    b"<anonymous>".to_vec()
                } else {
                    // SAFETY: Non-null prototype names point to live ObjString objects.
                    unsafe { (*name).as_bytes().to_vec() }
                }
            };
            let line = if proto.is_null() {
                0
            } else {
                // SAFETY: `proto` is a live ObjProto.
                unsafe { (*proto).get_line(frame.pc as u32) }
            };
            frames.push(crate::vm::CapturedTraceFrame {
                source_name,
                fn_name,
                is_native: false,
                omitted_tail_calls: 0,
                line,
                pc: frame.pc as u32,
            });
        }
        frames
    }

    pub fn execute(&mut self, callee: Value, args: &[Value]) -> Result<Value, RaisedError> {
        self.suspended_execution = None;
        self.last_yield_dest = None;
        self.last_error_trace.clear();
        self.call_value(callee, args)
    }

    pub fn resume_suspended(
        &mut self,
        suspended: crate::vm::SuspendedExecution,
        resume_value: Value,
    ) -> Result<Value, RaisedError> {
        self.suspended_execution = None;
        self.last_yield_dest = None;
        self.last_error_trace.clear();
        let closure = suspended.closure;
        if closure.is_null() {
            return Err(RaisedError::runtime(
                "Invalid suspended closure",
                Value::NIL,
            ));
        }
        // SAFETY: `closure` is a live ObjClosure from the suspension.
        let proto = unsafe { (*closure).proto };
        if proto.is_null() {
            return Err(RaisedError::runtime("Closure has no prototype", Value::NIL));
        }
        let mut regs = suspended.regs;
        let resume_reg = suspended.resume_reg as usize;
        let Some(slot) = regs.get_mut(resume_reg) else {
            return Err(RaisedError::runtime("Register out of bounds", Value::NIL));
        };
        *slot = resume_value;
        let frame_id = self.next_frame_id;
        self.next_frame_id += 1;
        let frame_open_top = self.open_top;
        self.open_top = 0;
        self.frames.push(ActiveFrame {
            id: frame_id,
            regs: regs.as_mut_ptr(),
            reg_count: regs.len(),
            closure,
            open_top: frame_open_top,
            pc: suspended.next_pc,
            line: 0,
            is_tail_call: false,
        });
        self.max_frame_depth = self.max_frame_depth.max(self.frames.len());
        self.profile_call(proto);
        self.debug.last_line = 0;
        self.fire_call_hook(proto);
        let result = self.run_loop(
            proto,
            closure,
            frame_id,
            &mut regs,
            &suspended.varargs,
            suspended.next_pc,
        );
        if let Err(error) = &result
            && error.status == ElaraStatus::Yield
            && (self.frames.len() == 1
                || self
                    .fiber_boundary_depth
                    .is_some_and(|depth| self.frames.len() == depth + 1))
        {
            let pc = self.frames.last().map(|frame| frame.pc).unwrap_or(0);
            let resume_reg = self.last_yield_dest.unwrap_or(0);
            self.suspended_execution = Some(crate::vm::SuspendedExecution {
                closure,
                regs: regs.clone(),
                varargs: suspended.varargs,
                next_pc: pc + 1,
                resume_reg,
            });
        }
        self.close_frame_upvalues(frame_id);
        self.iterators.retain(|(frame, _), _| *frame != frame_id);
        if let Err(error) = &result
            && !matches!(error.status, ElaraStatus::ErrGas | ElaraStatus::ErrOom)
        {
            let (line, pc) = self
                .frames
                .last()
                .map(|frame| (frame.line, frame.pc))
                .unwrap_or((0, 0));
            self.fire_ret_hook(proto, line, pc);
        }
        self.frames.pop();
        self.open_top = frame_open_top;
        match result {
            Ok(RunOutcome::Return(value)) => Ok(value),
            Ok(RunOutcome::TailCall { callee, args }) => self.call_value(callee, &args),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn call_value(
        &mut self,
        callee: Value,
        args: &[Value],
    ) -> Result<Value, RaisedError> {
        match callee.obj_type() {
            Some(ObjType::Closure) => {
                let closure = callee.as_obj().cast::<ObjClosure>();
                self.call_closure(closure, args)
            }
            Some(ObjType::NativeFn) => {
                let pointer = callee.as_obj().cast::<ObjNativeFn>();
                // SAFETY: The value tag was verified as ObjType::NativeFn.
                let (function, data, name) =
                    unsafe { ((*pointer).function, (*pointer).data, (*pointer).name) };
                self.fire_native_call_hook(name);
                let result = function(self, args, data);
                self.fire_native_ret_hook(name);
                result
            }
            Some(ObjType::Table) => {
                if let Some(call) = crate::value::metamethods::lookup_metamethod(callee, "__call")
                    && self.is_callable(call)
                {
                    let mut forwarded = Vec::with_capacity(args.len() + 1);
                    forwarded.push(callee);
                    forwarded.extend_from_slice(args);
                    return self.call_value(call, &forwarded);
                }
                Err(self.call_error(callee))
            }
            _ => Err(self.call_error(callee)),
        }
    }

    fn call_error(&self, callee: Value) -> RaisedError {
        self.runtime_error(format!(
            "Attempt to call a non-function value ({})",
            crate::types::value_type_name(callee)
        ))
    }

    fn call_closure(
        &mut self,
        closure: *mut ObjClosure,
        args: &[Value],
    ) -> Result<Value, RaisedError> {
        let frame_id = self.next_frame_id;
        self.next_frame_id += 1;
        let frame_open_top = self.open_top;
        self.open_top = 0;
        let mut current_closure = closure;
        let mut current_args = args.to_vec();
        let mut is_tail_call = false;
        let outcome = loop {
            if self.frames.len() >= ELARA_MAX_CALL_DEPTH {
                break Err(self.runtime_error("Fiber stack overflow"));
            }
            // SAFETY: `current_closure` is a live ObjClosure from a Value.
            let proto = unsafe { (*current_closure).proto };
            if proto.is_null() {
                break Err(self.runtime_error("Closure has no prototype"));
            }
            // SAFETY: `proto` is a live ObjProto.
            let num_params = unsafe { (*proto).num_params as usize };
            let variadic = unsafe { (*proto).is_vararg != 0 };
            if variadic {
                if current_args.len() < num_params {
                    break Err(self.runtime_error(format!(
                        "Wrong number of arguments: expected at least {num_params}, got {}",
                        current_args.len()
                    )));
                }
            } else if current_args.len() != num_params {
                break Err(self.runtime_error(format!(
                    "Wrong number of arguments: expected {num_params}, got {}",
                    current_args.len()
                )));
            }
            // SAFETY: `proto.max_stack_size` is the frame's allocated register count.
            let max_stack = unsafe { (*proto).max_stack_size as usize }
                .max(num_params + 1)
                .max(1);
            let mut regs = vec![Value::NIL; max_stack];
            for (index, value) in current_args.iter().take(num_params).enumerate() {
                regs[index] = *value;
            }
            let varargs = if variadic {
                current_args[num_params..].to_vec()
            } else {
                Vec::new()
            };
            self.frames.push(ActiveFrame {
                id: frame_id,
                regs: regs.as_mut_ptr(),
                reg_count: regs.len(),
                closure: current_closure,
                open_top: frame_open_top,
                pc: 0,
                line: 0,
                is_tail_call,
            });
            self.max_frame_depth = self.max_frame_depth.max(self.frames.len());
            self.profile_call(proto);
            self.debug.last_line = 0;
            self.fire_call_hook(proto);
            let result = self.run_loop(proto, current_closure, frame_id, &mut regs, &varargs, 0);
            if let Err(error) = &result
                && error.status == ElaraStatus::Yield
                && (self.frames.len() == 1
                    || self
                        .fiber_boundary_depth
                        .is_some_and(|depth| self.frames.len() == depth + 1))
            {
                let pc = self.frames.last().map(|frame| frame.pc).unwrap_or(0);
                let resume_reg = self.last_yield_dest.unwrap_or(0);
                self.suspended_execution = Some(crate::vm::SuspendedExecution {
                    closure: current_closure,
                    regs: regs.clone(),
                    varargs: varargs.clone(),
                    next_pc: pc + 1,
                    resume_reg,
                });
            }
            if let Err(error) = &result
                && error.status != ElaraStatus::Yield
                && self.last_error_trace.is_empty()
            {
                self.last_error_trace = self.capture_trace_frames();
            }
            self.close_frame_upvalues(frame_id);
            self.iterators.retain(|(frame, _), _| *frame != frame_id);
            if let Err(error) = &result
                && !matches!(error.status, ElaraStatus::ErrGas | ElaraStatus::ErrOom)
            {
                let (line, pc) = self
                    .frames
                    .last()
                    .map(|frame| (frame.line, frame.pc))
                    .unwrap_or((0, 0));
                self.fire_ret_hook(proto, line, pc);
            }
            self.frames.pop();
            match result {
                Ok(RunOutcome::Return(value)) => break Ok(value),
                Err(error) => break Err(error),
                Ok(RunOutcome::TailCall { callee, args }) => {
                    if callee.obj_type() == Some(ObjType::Closure) {
                        current_closure = callee.as_obj().cast::<ObjClosure>();
                        current_args = args;
                        is_tail_call = true;
                        continue;
                    }
                    break self.call_value(callee, &args);
                }
            }
        };
        self.open_top = frame_open_top;
        outcome
    }

    fn protected_call_value(
        &mut self,
        callee: Value,
        args: &[Value],
    ) -> Result<Value, RaisedError> {
        match self.call_value(callee, args) {
            Ok(value) => self.new_tuple(&[Value::TRUE, value]),
            Err(error) if is_catchable_status(error.status) => {
                let payload = if error.payload.is_nil() {
                    self.new_string(error.message.as_bytes())?
                } else {
                    error.payload
                };
                self.new_tuple(&[Value::FALSE, payload])
            }
            Err(error) => Err(error),
        }
    }

    fn run_loop(
        &mut self,
        proto: *mut ObjProto,
        closure: *mut ObjClosure,
        frame_id: u64,
        regs: &mut [Value],
        varargs: &[Value],
        initial_pc: usize,
    ) -> Result<RunOutcome, RaisedError> {
        // SAFETY: `proto` is a live prototype with `code_count` instructions.
        let code_count = unsafe { (*proto).code_count as usize };
        // SAFETY: `code` points to `code_count` instructions.
        let code = unsafe { (*proto).code };
        let mut pc = initial_pc;
        loop {
            if pc >= code_count {
                return Err(self.runtime_error("Function ended without return"));
            }
            let debug_active = self.debug.hook_mask != 0 || self.debug.profiler_enabled;
            let line = if debug_active {
                // SAFETY: `pc < code_count`; `proto` is a live prototype.
                unsafe { (*proto).get_line(pc as u32) }
            } else {
                0
            };
            if let Some(frame) = self.frames.last_mut() {
                frame.pc = pc;
                if debug_active {
                    frame.line = line;
                }
            }
            if debug_active {
                self.fire_line_hook(proto, line, pc);
                self.fire_count_hook(proto, line, pc);
            }
            // SAFETY: `pc < code_count` and `code` owns that many instructions.
            let instruction = unsafe { *code.add(pc) };
            let opcode = instruction.opcode_raw();
            if self.debug.profiler_enabled {
                self.profile_instruction(opcode);
            }
            let a = instruction.a();
            let b = instruction.b();
            let c = instruction.c();
            match opcode {
                OP_NOP => {}
                OP_MOVE => {
                    let value = reg(regs, b)?;
                    set_reg(regs, a, value)?;
                }
                OP_LOADI => {
                    set_reg(regs, a, Value::from_i48(i64::from(instruction.sbx())))?;
                }
                OP_LOADK => {
                    let value = constant(proto, instruction.bx())?;
                    set_reg(regs, a, value)?;
                }
                OP_LOADNIL => {
                    for index in 0..b as usize {
                        let target = (a as usize).saturating_add(index);
                        if let Some(slot) = regs.get_mut(target) {
                            *slot = Value::NIL;
                        }
                    }
                }
                OP_LOADBOOL => {
                    set_reg(regs, a, Value::from_bool(b != 0))?;
                    if c != 0 {
                        pc += 1;
                    }
                }
                OP_GETUPVAL => {
                    // SAFETY: `closure` is live and B is bounds-checked.
                    let count = unsafe { (*closure).upvalue_count };
                    if b >= count {
                        return Err(self.runtime_error("Upvalue index out of bounds"));
                    }
                    let upvalue = unsafe { *(*closure).upvalues.add(b as usize) };
                    if upvalue.is_null() {
                        return Err(self.runtime_error("Upvalue cell is null"));
                    }
                    // SAFETY: The upvalue is live and its location points to a live Value.
                    let value = unsafe { *(*upvalue).location };
                    set_reg(regs, a, value)?;
                }
                OP_SETUPVAL => {
                    let value = reg(regs, a)?;
                    // SAFETY: `closure` is live and B is bounds-checked.
                    let count = unsafe { (*closure).upvalue_count };
                    if b >= count {
                        return Err(self.runtime_error("Upvalue index out of bounds"));
                    }
                    let upvalue = unsafe { *(*closure).upvalues.add(b as usize) };
                    if upvalue.is_null() {
                        return Err(self.runtime_error("Upvalue cell is null"));
                    }
                    // SAFETY: The upvalue is live and its location is writable.
                    unsafe { *(*upvalue).location = value };
                    // SAFETY: `upvalue` is a live cell.
                    unsafe {
                        gc_barrier_forward(upvalue.cast::<GcHeader>(), value);
                    }
                }
                OP_CLOSE => {
                    self.close_upvalues_from(frame_id, a);
                }
                OP_NEWARRAY => {
                    let array = self.new_array(&[])?;
                    let _ = b;
                    set_reg(regs, a, array)?;
                }
                OP_NEWTABLE => {
                    let table = self.new_table(&[])?;
                    set_reg(regs, a, table)?;
                }
                OP_NEWSTRUCT => {
                    let type_value = constant(proto, instruction.bx())?;
                    if !type_value.is_obj_type(ObjType::StructType) {
                        return Err(self.runtime_error("NEWSTRUCT expects a struct type"));
                    }
                    let Some(descriptor) =
                        NonNull::new(type_value.as_obj().cast::<ObjStructType>())
                    else {
                        return Err(self.runtime_error("NEWSTRUCT expects a struct type"));
                    };
                    let alloc = &mut *self.alloc;
                    let all_objects = &mut *self.all_objects;
                    let Some(instance) =
                        ObjStruct::new(alloc, all_objects, self.gc_color, descriptor)
                    else {
                        return Err(RaisedError::at(
                            ElaraStatus::ErrOom,
                            "Out of memory",
                            Value::NIL,
                        ));
                    };
                    let value = Value::from_obj(instance.cast::<GcHeader>(), ObjType::Struct);
                    set_reg(regs, a, value)?;
                }
                OP_NEWENUM => {
                    let type_value = constant(proto, u16::from(b))?;
                    if !type_value.is_obj_type(ObjType::EnumType) {
                        return Err(self.runtime_error("NEWENUM expects an enum type"));
                    }
                    let Some(descriptor) = NonNull::new(type_value.as_obj().cast::<ObjEnumType>())
                    else {
                        return Err(self.runtime_error("NEWENUM expects an enum type"));
                    };
                    let alloc = &mut *self.alloc;
                    let all_objects = &mut *self.all_objects;
                    let Some(instance) =
                        ObjEnum::new(alloc, all_objects, self.gc_color, descriptor, u32::from(c))
                    else {
                        return Err(RaisedError::at(
                            ElaraStatus::ErrOom,
                            "Out of memory",
                            Value::NIL,
                        ));
                    };
                    let value = Value::from_obj(instance.cast::<GcHeader>(), ObjType::Enum);
                    set_reg(regs, a, value)?;
                }
                OP_NEWTUPLE => {
                    if c == 0 {
                        return Err(self.runtime_error("NEWTUPLE requires at least one element"));
                    }
                    let mut values = Vec::with_capacity(c as usize);
                    for index in 0..c as usize {
                        values.push(reg(regs, b.saturating_add(index as u8))?);
                    }
                    let alloc = &mut *self.alloc;
                    let all_objects = &mut *self.all_objects;
                    let Some(tuple) =
                        ObjTuple::from_values(alloc, all_objects, self.gc_color, &values)
                    else {
                        return Err(RaisedError::at(
                            ElaraStatus::ErrOom,
                            "Out of memory",
                            Value::NIL,
                        ));
                    };
                    let value = Value::from_obj(tuple.cast::<GcHeader>(), ObjType::Tuple);
                    set_reg(regs, a, value)?;
                }
                OP_GETTAB => {
                    let container = reg(regs, b)?;
                    let key = reg(regs, c)?;
                    let value = self.get_index(container, key)?;
                    set_reg(regs, a, value)?;
                }
                OP_SETTAB => {
                    let container = reg(regs, a)?;
                    let key = reg(regs, b)?;
                    let value = reg(regs, c)?;
                    self.set_index(container, key, value)?;
                }
                OP_GETI => {
                    let container = reg(regs, b)?;
                    let value = self.get_index(container, Value::from_i48(i64::from(c)))?;
                    set_reg(regs, a, value)?;
                }
                OP_SETI => {
                    let container = reg(regs, a)?;
                    let value = reg(regs, c)?;
                    self.set_index(container, Value::from_i48(i64::from(b)), value)?;
                }
                OP_GETFIELD => {
                    let object = reg(regs, b)?;
                    let key_value = constant(proto, u16::from(c))?;
                    let key = key_bytes(key_value)?;
                    let value = if object.is_obj_type(ObjType::Table) {
                        if let Some(value) = self.ic_table_get(proto, pc, object, key_value) {
                            value
                        } else {
                            let value = self.get_field(object, &key)?;
                            self.ic_table_update(proto, pc, object, key_value);
                            value
                        }
                    } else if object.is_obj_type(ObjType::Struct)
                        || object.is_obj_type(ObjType::Enum)
                    {
                        if let Some(value) = self.ic_struct_get(proto, pc, object, &key) {
                            value
                        } else {
                            let value = self.get_field(object, &key)?;
                            self.ic_struct_update(proto, pc, object, &key);
                            value
                        }
                    } else {
                        self.get_field(object, &key)?
                    };
                    set_reg(regs, a, value)?;
                }
                OP_SETFIELD => {
                    let object = reg(regs, a)?;
                    let value = reg(regs, c)?;
                    let key_value = constant(proto, u16::from(b))?;
                    let key = key_bytes(key_value)?;
                    if object.is_obj_type(ObjType::StructType)
                        || object.is_obj_type(ObjType::EnumType)
                    {
                        self.register_method(object, &key, value)?;
                    } else if object.is_obj_type(ObjType::Table) {
                        let handled = !value.is_nil()
                            && self.ic_table_write(proto, pc, object, key_value, value)?;
                        if !handled {
                            self.set_field(object, &key, value)?;
                            self.ic_table_update(proto, pc, object, key_value);
                        }
                    } else if object.is_obj_type(ObjType::Struct)
                        || object.is_obj_type(ObjType::Enum)
                    {
                        if self
                            .ic_struct_write(proto, pc, object, &key, value)?
                            .is_none()
                        {
                            self.set_field(object, &key, value)?;
                            self.ic_struct_update(proto, pc, object, &key);
                        }
                    } else {
                        self.set_field(object, &key, value)?;
                    }
                }
                OP_SETLIST => {
                    let array = reg(regs, a)?;
                    let start = c as usize;
                    let count = b as usize;
                    let mut values = Vec::with_capacity(count);
                    for index in 0..count {
                        values.push(reg(regs, (start + index) as u8)?);
                    }
                    let alloc = &mut *self.alloc;
                    for value in values {
                        let Some(array_ref) = array.is_obj_type(ObjType::Array).then(|| {
                            // SAFETY: Tag verified as ObjType::Array.
                            unsafe { &*array.as_obj().cast::<ObjArray>() }
                        }) else {
                            return Err(self.runtime_error("SETLIST expects an array"));
                        };
                        let index = Value::from_i48(i64::from(array_ref.len));
                        array_set(array, index, value, alloc).map_err(|error| {
                            RaisedError::at(error.status, error.message, Value::NIL)
                        })?;
                    }
                }
                OP_SELF => {
                    let receiver = reg(regs, b)?;
                    let key_value = constant(proto, u16::from(c))?;
                    let key = key_bytes(key_value)?;
                    let method = if receiver.is_obj_type(ObjType::Table) {
                        if let Some(method) = self.ic_table_get(proto, pc, receiver, key_value) {
                            method
                        } else {
                            let method = self.resolve_method(receiver, &key)?;
                            self.ic_table_update(proto, pc, receiver, key_value);
                            method
                        }
                    } else if receiver.is_obj_type(ObjType::Struct)
                        || receiver.is_obj_type(ObjType::Enum)
                    {
                        if let Some(methods) = self.ic_method_table(receiver) {
                            if let Some(method) = self.ic_table_get(proto, pc, methods, key_value) {
                                method
                            } else {
                                let method = self.resolve_method(receiver, &key)?;
                                self.ic_table_update(proto, pc, methods, key_value);
                                method
                            }
                        } else {
                            self.resolve_method(receiver, &key)?
                        }
                    } else {
                        self.resolve_method(receiver, &key)?
                    };
                    set_reg(regs, a, method)?;
                    set_reg(regs, a.saturating_add(1), receiver)?;
                }
                OP_ADD | OP_SUB | OP_MUL | OP_DIV | OP_MOD | OP_POW | OP_BAND | OP_BOR
                | OP_BXOR | OP_SHL | OP_SHR => {
                    let left = reg(regs, b)?;
                    let right = if matches!(opcode, OP_ADD | OP_SUB | OP_MUL | OP_DIV | OP_MOD)
                        && c & 0x80 != 0
                    {
                        constant(proto, u16::from(c & 0x7F))?
                    } else {
                        reg(regs, c)?
                    };
                    let operator = match opcode {
                        OP_ADD => BinaryOp::Add,
                        OP_SUB => BinaryOp::Sub,
                        OP_MUL => BinaryOp::Mul,
                        OP_DIV => BinaryOp::Div,
                        OP_MOD => BinaryOp::Mod,
                        OP_POW => BinaryOp::Pow,
                        OP_BAND => BinaryOp::BitAnd,
                        OP_BOR => BinaryOp::BitOr,
                        OP_BXOR => BinaryOp::BitXor,
                        OP_SHL => BinaryOp::Shl,
                        OP_SHR => BinaryOp::Shr,
                        _ => unreachable!(),
                    };
                    let value = self.binary_value(operator, left, right)?;
                    set_reg(regs, a, value)?;
                }
                OP_ADDI => {
                    let left = reg(regs, b)?;
                    let right = Value::from_i48(i64::from(c as i8));
                    let value = self.binary_value(BinaryOp::Add, left, right)?;
                    set_reg(regs, a, value)?;
                }
                OP_UNM => {
                    let value = reg(regs, b)?;
                    let result = self.unary_value(UnaryOp::Neg, value)?;
                    set_reg(regs, a, result)?;
                }
                OP_BNOT => {
                    let value = reg(regs, b)?;
                    let result = self.unary_value(UnaryOp::BitNot, value)?;
                    set_reg(regs, a, result)?;
                }
                OP_NOT => {
                    let value = reg(regs, b)?;
                    let result = self.unary_value(UnaryOp::Not, value)?;
                    set_reg(regs, a, result)?;
                }
                OP_LEN => {
                    let value = reg(regs, b)?;
                    let result = self.unary_value(UnaryOp::Len, value)?;
                    set_reg(regs, a, result)?;
                }
                OP_IN => {
                    let element = reg(regs, b)?;
                    let container = reg(regs, c)?;
                    let result = self.in_value(element, container)?;
                    set_reg(regs, a, Value::from_bool(result))?;
                }
                OP_CONCAT_N => {
                    let mut parts = Vec::with_capacity(c as usize);
                    for index in 0..c as usize {
                        parts.push(reg(regs, b.saturating_add(index as u8))?);
                    }
                    let value = self.concat_strings(&parts)?;
                    set_reg(regs, a, value)?;
                }
                OP_CLOSURE => {
                    let child = {
                        // SAFETY: `proto` is live and Bx is bounds-checked.
                        let count = unsafe { (*proto).proto_count };
                        if instruction.bx() >= count {
                            return Err(self.runtime_error("Child prototype out of bounds"));
                        }
                        // SAFETY: `protos` owns `proto_count` pointers.
                        unsafe { *(*proto).protos.add(instruction.bx() as usize) }
                    };
                    if child.is_null() {
                        return Err(self.runtime_error("Child prototype is null"));
                    }
                    let frame = self
                        .frames
                        .last()
                        .ok_or_else(|| self.runtime_error("No active frame for OP_CLOSURE"))?;
                    let (frame_id, regs_ptr, reg_count, parent_closure) =
                        (frame.id, frame.regs, frame.reg_count, frame.closure);
                    let new_closure = self.allocate_closure(child)?;
                    let value = Value::from_obj(
                        NonNull::new(new_closure.cast::<GcHeader>()).expect("non-null"),
                        ObjType::Closure,
                    );
                    set_reg(regs, a, value)?;
                    // SAFETY: `child` is a live ObjProto with upvalue descriptors.
                    let upvalue_count = unsafe { (*child).upvalue_count as usize };
                    for index in 0..upvalue_count {
                        // SAFETY: `index < upvalue_count`.
                        let descriptor = unsafe { *(*child).upvalues.add(index) };
                        let upvalue = if descriptor.is_local != 0 {
                            if descriptor.index as usize >= reg_count {
                                return Err(self.runtime_error("Captured register out of bounds"));
                            }
                            // SAFETY: Register index was bounds-checked.
                            let location = unsafe { regs_ptr.add(descriptor.index as usize) };
                            self.capture_upvalue(frame_id, descriptor.index, location)?
                        } else {
                            // SAFETY: `parent_closure` is live and index is checked.
                            let parent_count = unsafe { (*parent_closure).upvalue_count };
                            if descriptor.index >= parent_count {
                                return Err(
                                    self.runtime_error("Parent upvalue index out of bounds")
                                );
                            }
                            // SAFETY: `upvalues` owns `parent_count` pointers.
                            unsafe { *(*parent_closure).upvalues.add(descriptor.index as usize) }
                        };
                        // SAFETY: `new_closure` owns `upvalue_count` pointers.
                        unsafe { *(*new_closure).upvalues.add(index) = upvalue };
                    }
                }
                OP_ARRAYSPREAD => {
                    let array = reg(regs, a)?;
                    let spread = reg(regs, b)?;
                    let values = array_values(spread)?;
                    let alloc = &mut *self.alloc;
                    for value in values {
                        let Some(array_ref) = array.is_obj_type(ObjType::Array).then(|| {
                            // SAFETY: Tag verified as ObjType::Array.
                            unsafe { &*array.as_obj().cast::<ObjArray>() }
                        }) else {
                            return Err(self.runtime_error("ARRAYSPREAD expects an array"));
                        };
                        let index = Value::from_i48(i64::from(array_ref.len));
                        array_set(array, index, value, alloc).map_err(|error| {
                            RaisedError::at(error.status, error.message, Value::NIL)
                        })?;
                    }
                }
                OP_CALL | OP_TAILCALL | OP_PCALL => {
                    self.charge_gas(1)?;
                    let callee = reg(regs, a)?;
                    let open_top = self.frames.last().map(|frame| frame.open_top).unwrap_or(0);
                    let args = resolve_call_args(regs, a, b, open_top)?;
                    match opcode {
                        OP_CALL => {
                            let result = self.call_value(callee, &args)?;
                            if c == 1 {
                                set_reg(regs, a, result)?;
                            }
                        }
                        OP_TAILCALL => {
                            return Ok(RunOutcome::TailCall { callee, args });
                        }
                        OP_PCALL => {
                            let result = self.protected_call_value(callee, &args)?;
                            set_reg(regs, a, result)?;
                        }
                        _ => unreachable!(),
                    }
                }
                OP_CALL_ARR | OP_TAILCALL_ARR | OP_PCALL_ARR => {
                    self.charge_gas(1)?;
                    let callee = reg(regs, a)?;
                    let args_array = reg(regs, b)?;
                    let args = array_values(args_array)?;
                    match opcode {
                        OP_CALL_ARR => {
                            let result = self.call_value(callee, &args)?;
                            if c == 1 {
                                set_reg(regs, a, result)?;
                            }
                        }
                        OP_TAILCALL_ARR => {
                            return Ok(RunOutcome::TailCall { callee, args });
                        }
                        OP_PCALL_ARR => {
                            let result = self.protected_call_value(callee, &args)?;
                            set_reg(regs, a, result)?;
                        }
                        _ => unreachable!(),
                    }
                }
                OP_VARARG => {
                    let array = self.new_array(varargs)?;
                    set_reg(regs, a, array)?;
                }
                OP_YIELD => {
                    if self.c_boundary_depth > 0 {
                        return Err(self.runtime_error("Cannot yield across C-FFI call boundary"));
                    }
                    let value = if b != 0 { reg(regs, a)? } else { Value::NIL };
                    self.last_yield_dest = Some(a);
                    return Err(RaisedError::at(
                        ElaraStatus::Yield,
                        "Execution yielded",
                        value,
                    ));
                }
                OP_RETURN => {
                    let value = if b != 0 { reg(regs, a)? } else { Value::NIL };
                    // SAFETY: `proto` is a live prototype and `pc < code_count`.
                    let line = unsafe { (*proto).get_line(pc as u32) };
                    self.fire_ret_hook(proto, line, pc);
                    return Ok(RunOutcome::Return(value));
                }
                OP_GETTAG => {
                    let value = reg(regs, b)?;
                    let tag = if value.is_obj_type(ObjType::Enum) {
                        // SAFETY: The value tag was verified as ObjType::Enum.
                        unsafe { (*value.as_obj().cast::<ObjEnum>()).variant as i64 }
                    } else {
                        -1
                    };
                    set_reg(regs, a, Value::from_i48(tag))?;
                }
                OP_ISTYPE => {
                    let type_value = constant(proto, instruction.bx())?;
                    let ty = type_ref_from_value(type_value)
                        .ok_or_else(|| self.runtime_error("ISTYPE expects a type constant"))?;
                    let value = reg(regs, a)?;
                    set_reg(regs, a, Value::from_bool(check_type(value, &ty)))?;
                }
                OP_CHECKTYPE => {
                    let type_value = constant(proto, instruction.bx())?;
                    let ty = type_ref_from_value(type_value)
                        .ok_or_else(|| self.runtime_error("CHECKTYPE expects a type constant"))?;
                    let value = reg(regs, a)?;
                    if !check_type(value, &ty) {
                        return Err(RaisedError::runtime(
                            type_mismatch_message(&ty, value),
                            Value::NIL,
                        ));
                    }
                }
                OP_FORPREP => {
                    if let LoopStep::Jump(target) =
                        self.for_prep(regs, a, instruction.sbx(), pc, code_count)?
                    {
                        pc = target;
                        continue;
                    }
                }
                OP_FORLOOP => {
                    self.charge_gas(1)?;
                    if let LoopStep::Jump(target) =
                        self.for_loop(regs, a, instruction.sbx(), pc, code_count)?
                    {
                        pc = target;
                        continue;
                    }
                }
                OP_FORIN => {
                    self.charge_gas(1)?;
                    if let LoopStep::Jump(target) =
                        self.for_in(frame_id, regs, a, instruction.sbx(), pc, code_count)?
                    {
                        pc = target;
                        continue;
                    }
                }
                OP_IMPORT => {
                    let key_value = constant(proto, instruction.bx())?;
                    let key = key_bytes(key_value)?;
                    let specifier = String::from_utf8_lossy(&key).into_owned();
                    let exports = self.import_module(&specifier)?;
                    set_reg(regs, a, exports)?;
                }
                OP_EQ | OP_LT | OP_LE => {
                    let left = reg(regs, b)?;
                    let right = rk_value(proto, regs, c)?;
                    let condition = match opcode {
                        OP_EQ => self.equal_value(left, right)?,
                        OP_LT => self.compare_value(BinaryOp::Lt, left, right)?,
                        OP_LE => self.compare_value(BinaryOp::Le, left, right)?,
                        _ => unreachable!(),
                    };
                    let taken = condition == (a != 0);
                    let jump = trailing_jump(code, pc, code_count)?;
                    pc = fused_target(pc, jump, taken, code_count)?;
                    continue;
                }
                OP_EQI | OP_LTI | OP_LEI => {
                    let left = reg(regs, b)?;
                    let right = Value::from_i48(i64::from(c as i8));
                    let condition = match opcode {
                        OP_EQI => self.equal_value(left, right)?,
                        OP_LTI => self.compare_value(BinaryOp::Lt, left, right)?,
                        OP_LEI => self.compare_value(BinaryOp::Le, left, right)?,
                        _ => unreachable!(),
                    };
                    let taken = condition == (a != 0);
                    let jump = trailing_jump(code, pc, code_count)?;
                    pc = fused_target(pc, jump, taken, code_count)?;
                    continue;
                }
                OP_TEST => {
                    let value = reg(regs, a)?;
                    let taken = value.is_truthy() == (c != 0);
                    let jump = trailing_jump(code, pc, code_count)?;
                    pc = fused_target(pc, jump, taken, code_count)?;
                    continue;
                }
                OP_TESTSET => {
                    let value = reg(regs, b)?;
                    let taken = value.is_truthy() == (c != 0);
                    if taken {
                        set_reg(regs, a, value)?;
                    }
                    let jump = trailing_jump(code, pc, code_count)?;
                    pc = fused_target(pc, jump, taken, code_count)?;
                    continue;
                }
                OP_COALESCE => {
                    let value = reg(regs, b)?;
                    let taken = !value.is_nil();
                    if taken {
                        set_reg(regs, a, value)?;
                    }
                    let jump = trailing_jump(code, pc, code_count)?;
                    pc = fused_target(pc, jump, taken, code_count)?;
                    continue;
                }
                OP_JMP => {
                    if instruction.sj() <= 0 {
                        self.charge_gas(1)?;
                    }
                    let target = pc as i64 + 1 + i64::from(instruction.sj());
                    if target < 0 || target >= code_count as i64 {
                        return Err(self.runtime_error("Jump target out of bounds"));
                    }
                    pc = target as usize;
                    continue;
                }
                _ => {
                    return Err(
                        self.runtime_error(format!("Opcode 0x{opcode:02X} is not implemented yet"))
                    );
                }
            }
            pc += 1;
        }
    }
}
