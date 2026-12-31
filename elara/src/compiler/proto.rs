use core::mem::size_of;
use core::ptr::NonNull;
use std::collections::BTreeMap;

use crate::ast::Span;
use crate::gc::GcAllocator;
use crate::status::ElaraStatus;
use crate::value::{GcHeader, InternPool, ObjBoxedI64, ObjString, ObjType, Value, val_from_i64};

use super::{CompileError, ConstValue, Instruction};

pub const PROTO_FLAG_MODULE: u8 = 1 << 0;
pub const PROTO_FLAG_METHOD: u8 = 1 << 1;

pub const ELARA_MAX_REGISTERS: usize = 255;
pub const ELARA_MAX_LOCALS: usize = 200;
pub const ELARA_MAX_UPVALUES: usize = 255;
pub const ELARA_MAX_CONSTANTS: usize = 65535;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpvalDesc {
    pub index: u8,
    pub is_local: u8,
    pub is_const: u8,
    pub reserved: u8,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineRun {
    pub line: u32,
    pub count: u32,
}

#[repr(C, align(8))]
pub struct ObjProto {
    pub header: GcHeader,
    pub code: *mut Instruction,
    pub ic_slots: *mut u32,
    pub constants: *mut Value,
    pub protos: *mut *mut ObjProto,
    pub upvalues: *mut UpvalDesc,
    pub line_runs: *mut LineRun,
    pub source_name: *mut ObjString,
    pub name: *mut ObjString,
    pub code_count: u32,
    pub code_capacity: u32,
    pub line_run_count: u32,
    pub line_run_capacity: u32,
    pub const_count: u16,
    pub const_capacity: u16,
    pub proto_count: u16,
    pub proto_capacity: u16,
    pub num_params: u8,
    pub is_vararg: u8,
    pub max_stack_size: u8,
    pub upvalue_count: u8,
    pub flags: u8,
}

impl ObjProto {
    #[must_use]
    pub fn get_line(&self, pc: u32) -> u32 {
        if self.line_runs.is_null() || self.line_run_count == 0 {
            return 0;
        }
        let mut start = 0u32;
        for index in 0..self.line_run_count as usize {
            // SAFETY: `index < line_run_count` and `line_runs` owns that many
            // initialized LineRun entries.
            let run = unsafe { &*self.line_runs.add(index) };
            let end = start.saturating_add(run.count);
            if pc >= start && pc < end {
                return run.line;
            }
            start = end;
        }
        0
    }
}

pub struct ProtoContext<'a> {
    pub alloc: &'a mut GcAllocator,
    pub all_objects: &'a mut *mut GcHeader,
    pub pool: &'a mut InternPool,
    pub gc_color: u8,
    pub type_descriptors: BTreeMap<String, Value>,
}

impl<'a> ProtoContext<'a> {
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
            type_descriptors: BTreeMap::new(),
        }
    }
}

pub struct ProtoBuilder {
    pub name: String,
    pub source_name: String,
    pub flags: u8,
    pub num_params: u8,
    pub is_vararg: bool,
    pub max_stack_size: u8,
    pub code: Vec<Instruction>,
    pub line_runs: Vec<LineRun>,
    pub constants: Vec<Value>,
    pub protos: Vec<*mut ObjProto>,
    pub upvalues: Vec<UpvalDesc>,
    constant_index: BTreeMap<u32, Vec<u16>>,
}

impl ProtoBuilder {
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            source_name: String::new(),
            flags: 0,
            num_params: 0,
            is_vararg: false,
            max_stack_size: 1,
            code: Vec::new(),
            line_runs: Vec::new(),
            constants: Vec::new(),
            protos: Vec::new(),
            upvalues: Vec::new(),
            constant_index: BTreeMap::new(),
        }
    }

    pub fn emit(&mut self, instruction: Instruction, line: u32) -> u32 {
        let pc = self.code.len() as u32;
        self.code.push(instruction);
        if let Some(last) = self.line_runs.last_mut()
            && last.line == line
        {
            last.count += 1;
        } else {
            self.line_runs.push(LineRun { line, count: 1 });
        }
        pc
    }

    pub fn add_constant(&mut self, value: Value, span: Span) -> Result<u16, CompileError> {
        if self.constants.len() >= ELARA_MAX_CONSTANTS {
            return Err(CompileError::syntax(
                "Constant pool overflow (max 65535)",
                span,
            ));
        }
        let hash = value.val_hash();
        if let Some(indices) = self.constant_index.get(&hash) {
            for &index in indices {
                if self.constants[index as usize].val_equal(value) {
                    return Ok(index);
                }
            }
        }
        let index = u16::try_from(self.constants.len())
            .map_err(|_| CompileError::syntax("Constant pool overflow (max 65535)", span))?;
        self.constants.push(value);
        self.constant_index.entry(hash).or_default().push(index);
        Ok(index)
    }

    pub fn add_constant_value(
        &mut self,
        context: &mut ProtoContext<'_>,
        value: ConstValue,
        span: Span,
    ) -> Result<u16, CompileError> {
        let materialized = match value {
            ConstValue::Nil => Value::NIL,
            ConstValue::Bool(value) => Value::from_bool(value),
            ConstValue::Int(value) => val_from_i64(value, || {
                allocate_boxed_i64(
                    &mut *context.alloc,
                    &mut *context.all_objects,
                    context.gc_color,
                    value,
                )
            })
            .ok_or_else(oom_error)?,
            ConstValue::Float(value) => Value::from_f64(value),
            ConstValue::String(value) => {
                let alloc = &mut *context.alloc;
                let all_objects = &mut *context.all_objects;
                let Some(string) =
                    context
                        .pool
                        .new_string(alloc, all_objects, context.gc_color, value.as_bytes())
                else {
                    return Err(oom_error());
                };
                Value::from_obj(string.cast::<GcHeader>(), ObjType::String)
            }
        };
        self.add_constant(materialized, span)
    }

    pub fn add_upvalue(&mut self, descriptor: UpvalDesc, span: Span) -> Result<u8, CompileError> {
        if let Some(index) = self.upvalues.iter().position(|item| *item == descriptor) {
            return Ok(index as u8);
        }
        if self.upvalues.len() >= ELARA_MAX_UPVALUES {
            return Err(CompileError::syntax("Too many upvalues (max 255)", span));
        }
        let index = self.upvalues.len() as u8;
        self.upvalues.push(descriptor);
        Ok(index)
    }

    pub fn add_child_proto(
        &mut self,
        proto: *mut ObjProto,
        span: Span,
    ) -> Result<u16, CompileError> {
        if self.protos.len() >= u16::MAX as usize {
            return Err(CompileError::syntax("Too many child prototypes", span));
        }
        let index = self.protos.len() as u16;
        self.protos.push(proto);
        Ok(index)
    }

    pub fn build(self, context: &mut ProtoContext<'_>) -> Result<*mut ObjProto, CompileError> {
        if self.constants.len() > ELARA_MAX_CONSTANTS {
            return Err(proto_error("Constant pool overflow (max 65535)"));
        }
        if self.upvalues.len() > ELARA_MAX_UPVALUES {
            return Err(proto_error("Too many upvalues (max 255)"));
        }
        if self.protos.len() > u16::MAX as usize {
            return Err(proto_error("Too many child prototypes"));
        }
        let code_count =
            u32::try_from(self.code.len()).map_err(|_| proto_error("Code overflow"))?;
        let line_run_count =
            u32::try_from(self.line_runs.len()).map_err(|_| proto_error("Line table overflow"))?;

        let mut allocated: Vec<(*mut u8, usize)> = Vec::new();
        let code_bytes = self.code.len() * size_of::<Instruction>();
        let code = take_buffer(context, code_bytes, &mut allocated)?;
        let ic_bytes = self.code.len() * size_of::<u32>();
        let ic_slots = take_buffer(context, ic_bytes, &mut allocated)?;
        let constant_bytes = self.constants.len() * size_of::<Value>();
        let constants = take_buffer(context, constant_bytes, &mut allocated)?;
        let proto_bytes = self.protos.len() * size_of::<*mut ObjProto>();
        let protos = take_buffer(context, proto_bytes, &mut allocated)?;
        let upvalue_bytes = self.upvalues.len() * size_of::<UpvalDesc>();
        let upvalues = take_buffer(context, upvalue_bytes, &mut allocated)?;
        let line_bytes = self.line_runs.len() * size_of::<LineRun>();
        let line_runs = take_buffer(context, line_bytes, &mut allocated)?;

        let source_name = {
            let alloc = &mut *context.alloc;
            let all_objects = &mut *context.all_objects;
            let Some(string) = context.pool.new_string(
                alloc,
                all_objects,
                context.gc_color,
                self.source_name.as_bytes(),
            ) else {
                free_allocated(context, &mut allocated);
                return Err(oom_error());
            };
            string.as_ptr()
        };
        let name = {
            let alloc = &mut *context.alloc;
            let all_objects = &mut *context.all_objects;
            let Some(string) =
                context
                    .pool
                    .new_string(alloc, all_objects, context.gc_color, self.name.as_bytes())
            else {
                free_allocated(context, &mut allocated);
                return Err(oom_error());
            };
            string.as_ptr()
        };

        let header_bytes = size_of::<ObjProto>();
        let Some(header_raw) = context.alloc.alloc_bytes(header_bytes) else {
            free_allocated(context, &mut allocated);
            return Err(oom_error());
        };
        let pointer = header_raw.as_ptr().cast::<ObjProto>();
        // SAFETY: All buffers were allocated with the exact sizes recorded in
        // the prototype fields; copying them transfers ownership to `pointer`.
        unsafe {
            if !code.is_null() {
                core::ptr::copy_nonoverlapping(
                    self.code.as_ptr(),
                    code.cast::<Instruction>(),
                    self.code.len(),
                );
            }
            if !ic_slots.is_null() {
                core::ptr::write_bytes(ic_slots.cast::<u32>(), 0, self.code.len());
            }
            if !constants.is_null() {
                core::ptr::copy_nonoverlapping(
                    self.constants.as_ptr(),
                    constants.cast::<Value>(),
                    self.constants.len(),
                );
            }
            if !protos.is_null() {
                core::ptr::copy_nonoverlapping(
                    self.protos.as_ptr(),
                    protos.cast::<*mut ObjProto>(),
                    self.protos.len(),
                );
            }
            if !upvalues.is_null() {
                core::ptr::copy_nonoverlapping(
                    self.upvalues.as_ptr(),
                    upvalues.cast::<UpvalDesc>(),
                    self.upvalues.len(),
                );
            }
            if !line_runs.is_null() {
                core::ptr::copy_nonoverlapping(
                    self.line_runs.as_ptr(),
                    line_runs.cast::<LineRun>(),
                    self.line_runs.len(),
                );
            }
            pointer.write(ObjProto {
                header: GcHeader::new(ObjType::Proto, context.gc_color),
                code: code.cast::<Instruction>(),
                ic_slots: ic_slots.cast::<u32>(),
                constants: constants.cast::<Value>(),
                protos: protos.cast::<*mut ObjProto>(),
                upvalues: upvalues.cast::<UpvalDesc>(),
                line_runs: line_runs.cast::<LineRun>(),
                source_name,
                name,
                code_count,
                code_capacity: code_count,
                line_run_count,
                line_run_capacity: line_run_count,
                const_count: self.constants.len() as u16,
                const_capacity: self.constants.len() as u16,
                proto_count: self.protos.len() as u16,
                proto_capacity: self.protos.len() as u16,
                num_params: self.num_params,
                is_vararg: u8::from(self.is_vararg),
                max_stack_size: self.max_stack_size,
                upvalue_count: self.upvalues.len() as u8,
                flags: self.flags,
            });
            (*pointer).header.next = *context.all_objects;
            *context.all_objects = pointer.cast::<GcHeader>();
        }
        Ok(pointer)
    }
}

fn take_buffer(
    context: &mut ProtoContext<'_>,
    bytes: usize,
    allocated: &mut Vec<(*mut u8, usize)>,
) -> Result<*mut u8, CompileError> {
    if bytes == 0 {
        return Ok(core::ptr::null_mut());
    }
    let Some(raw) = context.alloc.alloc_bytes(bytes) else {
        free_allocated(context, allocated);
        return Err(oom_error());
    };
    let pointer = raw.as_ptr();
    allocated.push((pointer, bytes));
    Ok(pointer)
}

fn free_allocated(context: &mut ProtoContext<'_>, allocated: &mut Vec<(*mut u8, usize)>) {
    for (pointer, bytes) in allocated.drain(..) {
        // SAFETY: `pointer` was allocated with `bytes` by `context.alloc`.
        unsafe {
            context.alloc.free_bytes(pointer, bytes);
        }
    }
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

fn proto_error(message: impl Into<String>) -> CompileError {
    CompileError {
        status: ElaraStatus::ErrSyntax,
        message: message.into(),
        line: 1,
        column: 1,
    }
}

fn oom_error() -> CompileError {
    CompileError {
        status: ElaraStatus::ErrOom,
        message: "Out of memory".to_string(),
        line: 1,
        column: 1,
    }
}
