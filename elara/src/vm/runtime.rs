use core::mem::size_of;
use core::ptr::{NonNull, null_mut};
use std::collections::BTreeMap;

use crate::compiler::{IterableIterator, ObjProto};
use crate::gc::{GcAllocator, gc_barrier_forward};
use crate::status::ElaraStatus;
use crate::value::{
    GcHeader, InternPool, ObjBoxedI64, ObjString, ObjTuple, ObjType, Value, array_from_values,
    table_from_entries,
};

use super::debug::DebugState;
use super::module::{ELARA_CAP_ALL, ModuleCache, ModuleError, RuntimeModuleLoader};
use super::{ObjUpvalue, RaisedError};

pub type NativeCall = for<'a> fn(&mut Vm<'a>, &[Value], usize) -> Result<Value, RaisedError>;

#[repr(C, align(8))]
pub struct ObjNativeFn {
    pub header: GcHeader,
    pub function: NativeCall,
    pub data: usize,
    pub name: *mut ObjString,
}

#[repr(C, align(8))]
pub struct ObjClosure {
    pub header: GcHeader,
    pub proto: *mut ObjProto,
    pub upvalue_count: u8,
    pub reserved: [u8; 7],
    pub upvalues: *mut *mut ObjUpvalue,
}

impl ObjClosure {
    /// # Safety
    /// `proto` must point to a live `ObjProto`.
    pub unsafe fn allocate(
        alloc: &mut GcAllocator,
        all_objects: &mut *mut GcHeader,
        gc_color: u8,
        proto: *mut ObjProto,
    ) -> Option<*mut Self> {
        // SAFETY: All callers pass a live ObjProto pointer.
        let count = unsafe { (*proto).upvalue_count as usize };
        let mut upvalues = null_mut();
        if count > 0 {
            let bytes = count.checked_mul(size_of::<*mut ObjUpvalue>())?;
            let raw = alloc.alloc_bytes(bytes)?;
            let pointers = raw.as_ptr().cast::<*mut ObjUpvalue>();
            // SAFETY: `pointers` owns `count` slots for upvalue pointers.
            unsafe {
                for index in 0..count {
                    pointers.add(index).write(null_mut());
                }
            }
            upvalues = pointers;
        }
        let Some(raw) = alloc.alloc_bytes(size_of::<Self>()) else {
            if !upvalues.is_null() {
                // SAFETY: `upvalues` was allocated with `count` pointer slots.
                unsafe {
                    alloc.free_bytes(upvalues.cast::<u8>(), count * size_of::<*mut ObjUpvalue>());
                }
            }
            return None;
        };
        let pointer = raw.as_ptr().cast::<Self>();
        // SAFETY: `raw` is an aligned allocation of `size_of::<Self>()`.
        unsafe {
            pointer.write(Self {
                header: GcHeader::new(ObjType::Closure, gc_color),
                proto,
                upvalue_count: count as u8,
                reserved: [0; 7],
                upvalues,
            });
            (*pointer).header.next = *all_objects;
            *all_objects = pointer.cast::<GcHeader>();
            Some(pointer)
        }
    }
}

pub(super) struct OpenUpvalue {
    pub frame_id: u64,
    pub register: u8,
    pub upvalue: *mut ObjUpvalue,
}

pub(super) struct ActiveFrame {
    pub id: u64,
    pub regs: *mut Value,
    pub reg_count: usize,
    pub closure: *mut ObjClosure,
    pub open_top: usize,
    pub pc: usize,
    pub line: u32,
    pub is_tail_call: bool,
}

pub struct SuspendedExecution {
    pub closure: *mut ObjClosure,
    pub regs: Vec<Value>,
    pub varargs: Vec<Value>,
    pub next_pc: usize,
    pub resume_reg: u8,
}

pub(crate) struct NativeFiberState {
    pub callable: Value,
    pub suspended: Option<SuspendedExecution>,
    pub fixed_params: u8,
}

pub struct Vm<'a> {
    pub alloc: &'a mut GcAllocator,
    pub all_objects: &'a mut *mut GcHeader,
    pub pool: &'a mut InternPool,
    pub gc_color: u8,
    pub open_top: usize,
    pub gas_limit: i64,
    pub gas_remaining: i64,
    pub module_cache: ModuleCache,
    pub module_loader: Option<Box<dyn RuntimeModuleLoader>>,
    pub(crate) native_fibers: BTreeMap<usize, NativeFiberState>,
    pub(crate) fiber_boundary_depth: Option<usize>,
    pub debug: DebugState,
    pub(super) frames: Vec<ActiveFrame>,
    pub(super) open_upvalues: Vec<OpenUpvalue>,
    pub(super) iterators: BTreeMap<(u64, u8), IterableIterator>,
    pub(super) next_frame_id: u64,
    pub(super) max_frame_depth: usize,
    pub(crate) c_boundary_depth: u32,
    pub(crate) last_yield_dest: Option<u8>,
    pub(crate) suspended_execution: Option<SuspendedExecution>,
    pub(crate) last_error_trace: Vec<crate::vm::CapturedTraceFrame>,
}

fn oom() -> RaisedError {
    RaisedError::at(ElaraStatus::ErrOom, "Out of memory", Value::NIL)
}

impl<'a> Vm<'a> {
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
            open_top: 0,
            gas_limit: 0,
            gas_remaining: 0,
            module_cache: ModuleCache::new(ELARA_CAP_ALL),
            module_loader: None,
            native_fibers: BTreeMap::new(),
            fiber_boundary_depth: None,
            debug: DebugState::new(),
            frames: Vec::new(),
            open_upvalues: Vec::new(),
            iterators: BTreeMap::new(),
            next_frame_id: 0,
            max_frame_depth: 0,
            c_boundary_depth: 0,
            last_yield_dest: None,
            suspended_execution: None,
            last_error_trace: Vec::new(),
        }
    }

    pub fn take_suspended_execution(&mut self) -> Option<SuspendedExecution> {
        self.suspended_execution.take()
    }

    pub fn take_error_trace(&mut self) -> Vec<crate::vm::CapturedTraceFrame> {
        core::mem::take(&mut self.last_error_trace)
    }

    #[must_use]
    pub fn gc_root_values(&self) -> Vec<Value> {
        let mut roots = Vec::new();
        for frame in &self.frames {
            if !frame.closure.is_null()
                && let Some(header) = NonNull::new(frame.closure.cast::<GcHeader>())
            {
                roots.push(Value::from_obj(header, ObjType::Closure));
            }
            if !frame.regs.is_null() {
                for index in 0..frame.reg_count {
                    // SAFETY: The active frame owns `reg_count` live register slots.
                    roots.push(unsafe { *frame.regs.add(index) });
                }
            }
        }
        for open in &self.open_upvalues {
            if let Some(header) = NonNull::new(open.upvalue.cast::<GcHeader>()) {
                roots.push(Value::from_obj(header, ObjType::Upvalue));
            }
        }
        roots.extend(self.module_cache.gc_values());
        roots
    }

    #[must_use]
    pub fn frame_depth(&self) -> usize {
        self.frames.len()
    }

    #[must_use]
    pub fn max_frame_depth(&self) -> usize {
        self.max_frame_depth
    }

    pub fn set_gas_limit(&mut self, limit: i64) {
        self.gas_limit = limit.max(0);
        self.gas_remaining = self.gas_limit;
    }

    #[must_use]
    pub fn gas_remaining(&self) -> i64 {
        if self.gas_limit == 0 {
            -1
        } else {
            self.gas_remaining
        }
    }

    pub(super) fn charge_gas(&mut self, amount: i64) -> Result<(), RaisedError> {
        if self.gas_limit == 0 {
            return Ok(());
        }
        self.gas_remaining = self.gas_remaining.saturating_sub(amount);
        if self.gas_remaining <= 0 {
            return Err(RaisedError::at(
                ElaraStatus::ErrGas,
                "Execution gas limit exhausted",
                Value::NIL,
            ));
        }
        Ok(())
    }

    pub fn module_cache_mut(&mut self) -> &mut ModuleCache {
        &mut self.module_cache
    }

    pub fn set_module_loader(&mut self, loader: Box<dyn RuntimeModuleLoader>) {
        self.module_loader = Some(loader);
    }

    pub(super) fn import_module(&mut self, specifier: &str) -> Result<Value, RaisedError> {
        if specifier == super::prelude::PRELUDE_IMPORT_KEY {
            return self.prelude_module();
        }
        let cache = &mut self.module_cache;
        let loader = self.module_loader.as_deref_mut();
        let result = match loader {
            Some(loader) => cache.op_import_key(specifier, loader),
            None => {
                let mut fallback =
                    |key: &str, _: &mut ModuleCache| Err(ModuleError::not_found(key));
                cache.op_import_key(specifier, &mut fallback)
            }
        };
        result.map_err(|error| RaisedError::at(error.status, error.message, Value::NIL))
    }

    fn link_header(&mut self, header: *mut GcHeader) {
        // SAFETY: `header` points to a freshly initialized object that is not
        // yet linked into the intrusive object list.
        unsafe {
            (*header).next = *self.all_objects;
            *self.all_objects = header;
        }
    }

    pub fn new_string(&mut self, bytes: &[u8]) -> Result<Value, RaisedError> {
        let string = {
            let alloc = &mut *self.alloc;
            let all_objects = &mut *self.all_objects;
            self.pool
                .new_string(alloc, all_objects, self.gc_color, bytes)
        }
        .ok_or_else(oom)?;
        Ok(Value::from_obj(string.cast::<GcHeader>(), ObjType::String))
    }

    pub fn new_array(&mut self, values: &[Value]) -> Result<Value, RaisedError> {
        let alloc = &mut *self.alloc;
        let all_objects = &mut *self.all_objects;
        array_from_values(values, alloc, all_objects, self.gc_color)
            .map_err(|error| RaisedError::at(error.status, error.message, Value::NIL))
    }

    pub fn new_tuple(&mut self, values: &[Value]) -> Result<Value, RaisedError> {
        let alloc = &mut *self.alloc;
        let all_objects = &mut *self.all_objects;
        let Some(tuple) = ObjTuple::from_values(alloc, all_objects, self.gc_color, values) else {
            return Err(oom());
        };
        Ok(Value::from_obj(tuple.cast::<GcHeader>(), ObjType::Tuple))
    }

    pub fn new_table(&mut self, entries: &[(Value, Value)]) -> Result<Value, RaisedError> {
        let alloc = &mut *self.alloc;
        let all_objects = &mut *self.all_objects;
        table_from_entries(entries, alloc, all_objects, self.gc_color)
            .map_err(|error| RaisedError::at(error.status, error.message, Value::NIL))
    }

    pub fn new_native(
        &mut self,
        name: &str,
        function: NativeCall,
        data: usize,
    ) -> Result<Value, RaisedError> {
        let name = self.new_string(name.as_bytes())?;
        let raw = self
            .alloc
            .alloc_bytes(size_of::<ObjNativeFn>())
            .ok_or_else(oom)?;
        let pointer = raw.as_ptr().cast::<ObjNativeFn>();
        // SAFETY: `raw` is an aligned allocation of `size_of::<ObjNativeFn>()`
        // bytes, and `name` is a live Value holding an ObjString pointer.
        unsafe {
            pointer.write(ObjNativeFn {
                header: GcHeader::new(ObjType::NativeFn, self.gc_color),
                function,
                data,
                name: name.as_obj().cast::<ObjString>(),
            });
        }
        self.link_header(pointer.cast::<GcHeader>());
        // SAFETY: `pointer` was just allocated and linked.
        Ok(unsafe {
            Value::from_obj(
                NonNull::new_unchecked(pointer.cast::<GcHeader>()),
                ObjType::NativeFn,
            )
        })
    }

    pub(super) fn allocate_boxed_value(&mut self, value: i64) -> Result<Value, RaisedError> {
        let raw = self
            .alloc
            .alloc_bytes(size_of::<ObjBoxedI64>())
            .ok_or_else(oom)?;
        let pointer = raw.as_ptr().cast::<ObjBoxedI64>();
        // SAFETY: `raw` is an aligned allocation of `size_of::<ObjBoxedI64>()`.
        unsafe {
            pointer.write(ObjBoxedI64::new(value, self.gc_color));
        }
        self.link_header(pointer.cast::<GcHeader>());
        Ok(unsafe {
            Value::from_obj(
                NonNull::new_unchecked(pointer.cast::<GcHeader>()),
                ObjType::BoxedI64,
            )
        })
    }

    pub fn new_closure(&mut self, proto: *mut ObjProto) -> Result<Value, RaisedError> {
        let closure = self.allocate_closure(proto)?;
        // SAFETY: `closure` was just allocated and is linked into all objects.
        Ok(unsafe {
            Value::from_obj(
                NonNull::new_unchecked(closure.cast::<GcHeader>()),
                ObjType::Closure,
            )
        })
    }

    pub(super) fn allocate_closure(
        &mut self,
        proto: *mut ObjProto,
    ) -> Result<*mut ObjClosure, RaisedError> {
        // SAFETY: `proto` is a live ObjProto supplied by the caller.
        unsafe {
            ObjClosure::allocate(
                &mut *self.alloc,
                &mut *self.all_objects,
                self.gc_color,
                proto,
            )
        }
        .ok_or_else(oom)
    }

    pub(super) fn capture_upvalue(
        &mut self,
        frame_id: u64,
        register: u8,
        location: *mut Value,
    ) -> Result<*mut ObjUpvalue, RaisedError> {
        if let Some(open) = self
            .open_upvalues
            .iter()
            .find(|open| open.frame_id == frame_id && open.register == register)
        {
            return Ok(open.upvalue);
        }
        let raw = self
            .alloc
            .alloc_bytes(size_of::<ObjUpvalue>())
            .ok_or_else(oom)?;
        let pointer = raw.as_ptr().cast::<ObjUpvalue>();
        // SAFETY: `raw` is an aligned allocation of `size_of::<ObjUpvalue>()`.
        unsafe {
            pointer.write(ObjUpvalue {
                header: GcHeader::new(ObjType::Upvalue, self.gc_color),
                location,
                closed: Value::NIL,
                next_open: null_mut(),
                stack_idx: u32::from(register),
                reserved: 0,
            });
        }
        self.link_header(pointer.cast::<GcHeader>());
        self.open_upvalues.push(OpenUpvalue {
            frame_id,
            register,
            upvalue: pointer,
        });
        Ok(pointer)
    }

    pub(super) fn close_upvalues_from(&mut self, frame_id: u64, min_register: u8) {
        let mut index = 0;
        while index < self.open_upvalues.len() {
            let open = &self.open_upvalues[index];
            if open.frame_id == frame_id && open.register >= min_register {
                let upvalue = self.open_upvalues.remove(index).upvalue;
                // SAFETY: `upvalue` is a live open ObjUpvalue in the list.
                let closed_value = unsafe {
                    let upvalue = &mut *upvalue;
                    if upvalue.stack_idx != ObjUpvalue::CLOSED_STACK_IDX {
                        upvalue.closed = *upvalue.location;
                        upvalue.location = &raw mut upvalue.closed;
                        upvalue.stack_idx = ObjUpvalue::CLOSED_STACK_IDX;
                        upvalue.next_open = null_mut();
                        Some(upvalue.closed)
                    } else {
                        None
                    }
                };
                if let Some(value) = closed_value {
                    // SAFETY: `upvalue` is a live closed cell.
                    unsafe {
                        gc_barrier_forward(upvalue.cast::<GcHeader>(), value);
                    }
                }
            } else {
                index += 1;
            }
        }
    }

    pub(super) fn close_frame_upvalues(&mut self, frame_id: u64) {
        self.close_upvalues_from(frame_id, 0);
    }
}
