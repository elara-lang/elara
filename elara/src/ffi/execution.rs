use std::ffi::CString;

use crate::compiler::{LoadFrame, parent_logical_key};
use crate::ffi::compile::{compile_loaded_closure, validate_module_path};
use crate::ffi::state::ElaraState;
use crate::library::{ModuleCandidateKind, candidate_paths};
use crate::status::ElaraStatus;
use crate::value::{ObjType, Value};
use crate::vm::{
    FiberStatus, ModuleCache, ModuleError, RaisedError, RuntimeModuleLoader, SuspendedExecution,
    Vm, format_dap_stack_trace, load_bytecode,
};

struct FfiRuntimeLoader {
    state: *mut ElaraState,
}

impl RuntimeModuleLoader for FfiRuntimeLoader {
    fn load(&mut self, key: &str, cache: &mut ModuleCache) -> Result<Value, ModuleError> {
        // SAFETY: The state pointer is valid for the duration of execution.
        let state = unsafe { &mut *self.state };
        state.load_runtime_module(key, cache)
    }
}

impl ElaraState {
    fn logical_module_frame(&self, key: &str) -> Option<LoadFrame> {
        self.module_anchor
            .as_ref()
            .map(|anchor| LoadFrame::new(anchor.clone(), parent_logical_key(key)))
    }
}

fn module_error_payload_text(value: Value) -> String {
    if !value.is_obj_type(ObjType::String) {
        return String::new();
    }
    // SAFETY: The value tag was verified as ObjType::String.
    let bytes = unsafe { (*value.as_obj().cast::<crate::value::ObjString>()).as_bytes() };
    String::from_utf8_lossy(bytes).into_owned()
}

impl ElaraState {
    fn execute_inner(
        &mut self,
        callable: Option<(Value, &[Value])>,
        suspended: Option<(SuspendedExecution, Value)>,
    ) -> Result<Value, RaisedError> {
        let state_pointer = self as *mut ElaraState;
        self.current_fiber = self.root_fiber;
        if !self.root_fiber.is_null() {
            // SAFETY: The root fiber is allocated and owned by this state.
            unsafe {
                (*self.root_fiber).status = FiberStatus::Running;
            }
        }
        let mut vm = Vm::new(
            &mut self.alloc,
            &mut self.all_objects,
            &mut self.pool,
            self.gc_color,
        );
        vm.gas_limit = self.gas_limit;
        vm.gas_remaining = self.gas_remaining;
        vm.module_cache_mut().set_capabilities(self.capabilities);
        std::mem::swap(&mut vm.module_cache, &mut self.module_cache);
        std::mem::swap(&mut vm.debug, &mut self.debug);
        vm.set_module_loader(Box::new(FfiRuntimeLoader {
            state: state_pointer,
        }));
        let previous_active_vm = self.active_vm;
        self.active_vm = (&mut vm as *mut Vm<'_>) as *mut core::ffi::c_void;
        let result = if let Some((callable, args)) = callable {
            vm.execute(callable, args)
        } else if let Some((suspended, resume_value)) = suspended {
            vm.resume_suspended(suspended, resume_value)
        } else {
            Ok(Value::NIL)
        };
        let trace_frames = match &result {
            Err(error) if error.status != ElaraStatus::Yield => {
                let trace = vm.take_error_trace();
                if trace.is_empty() {
                    vm.capture_trace_frames()
                } else {
                    trace
                }
            }
            _ => Vec::new(),
        };
        let dap_snapshot = format_dap_stack_trace(&vm);
        self.active_vm = previous_active_vm;
        let suspended_out = vm.take_suspended_execution();
        self.gas_remaining = vm.gas_remaining;
        std::mem::swap(&mut vm.module_cache, &mut self.module_cache);
        std::mem::swap(&mut vm.debug, &mut self.debug);
        drop(vm);
        self.last_dap_snapshot = dap_snapshot;
        match result {
            Ok(value) => {
                self.suspended = None;
                if !self.root_fiber.is_null() {
                    // SAFETY: The root fiber is allocated and owned by this state.
                    unsafe {
                        (*self.root_fiber).status = FiberStatus::Running;
                    }
                }
                self.current_fiber = self.root_fiber;
                Ok(value)
            }
            Err(error) => {
                if error.status == ElaraStatus::Yield {
                    self.suspended = suspended_out;
                    if !self.root_fiber.is_null() {
                        // SAFETY: The root fiber is allocated and owned by this state.
                        unsafe {
                            (*self.root_fiber).status = FiberStatus::Suspended;
                            (*self.root_fiber).resume_value = error.payload;
                            (*self.root_fiber).resume_has_value = 1;
                        }
                    }
                    self.current_fiber = self.root_fiber;
                } else {
                    self.suspended = None;
                    self.record_vm_error(&error, &trace_frames);
                    if !self.root_fiber.is_null() {
                        // SAFETY: The root fiber is allocated and owned by this state.
                        unsafe {
                            (*self.root_fiber).status = FiberStatus::Running;
                        }
                    }
                    self.current_fiber = self.root_fiber;
                }
                Err(error)
            }
        }
    }

    pub fn execute_callable_value(
        &mut self,
        callable: Value,
        args: &[Value],
    ) -> Result<Value, RaisedError> {
        self.execute_inner(Some((callable, args)), None)
    }

    fn execute_module_with_cache(
        &mut self,
        callable: Value,
        args: &[Value],
        cache: &mut ModuleCache,
    ) -> Result<Value, RaisedError> {
        let state_pointer = self as *mut ElaraState;
        self.current_fiber = self.root_fiber;
        if !self.root_fiber.is_null() {
            // SAFETY: The root fiber is allocated and owned by this state.
            unsafe {
                (*self.root_fiber).status = FiberStatus::Running;
            }
        }
        let mut vm = Vm::new(
            &mut self.alloc,
            &mut self.all_objects,
            &mut self.pool,
            self.gc_color,
        );
        vm.gas_limit = self.gas_limit;
        vm.gas_remaining = self.gas_remaining;
        vm.module_cache_mut().set_capabilities(self.capabilities);
        std::mem::swap(&mut vm.module_cache, cache);
        vm.set_module_loader(Box::new(FfiRuntimeLoader {
            state: state_pointer,
        }));
        let previous_active_vm = self.active_vm;
        self.active_vm = (&mut vm as *mut Vm<'_>) as *mut core::ffi::c_void;
        let result = vm.execute(callable, args);
        let dap_snapshot = format_dap_stack_trace(&vm);
        self.active_vm = previous_active_vm;
        self.gas_remaining = vm.gas_remaining;
        std::mem::swap(&mut vm.module_cache, cache);
        drop(vm);
        self.last_dap_snapshot = dap_snapshot;
        if !self.root_fiber.is_null() {
            // SAFETY: The root fiber is allocated and owned by this state.
            unsafe {
                (*self.root_fiber).status = FiberStatus::Running;
            }
        }
        self.current_fiber = self.root_fiber;
        result
    }

    pub fn resume_suspended_value(
        &mut self,
        suspended: SuspendedExecution,
        resume_value: Value,
    ) -> Result<Value, RaisedError> {
        self.execute_inner(None, Some((suspended, resume_value)))
    }

    fn load_module_from_bytes(
        &mut self,
        key: &str,
        bytes: &[u8],
        is_bytecode: bool,
        frame: Option<LoadFrame>,
        cache: &mut ModuleCache,
    ) -> Result<Value, ModuleError> {
        let closure = if is_bytecode {
            load_bytecode(
                bytes,
                &mut self.alloc,
                &mut self.all_objects,
                &mut self.pool,
                self.gc_color,
            )
            .map_err(|error| ModuleError {
                status: error.status,
                message: error.message,
            })?
        } else {
            let source = String::from_utf8_lossy(bytes);
            compile_loaded_closure(self, key, &source, frame.clone()).map_err(|error| {
                ModuleError {
                    status: error.status,
                    message: error.message,
                }
            })?
        };
        let pushed = frame.is_some();
        if let Some(frame) = frame {
            self.module_frames.push(frame);
        }
        let result = self.execute_module_with_cache(closure, &[], cache);
        if pushed {
            self.module_frames.pop();
        }
        let exports = result.map_err(|error| ModuleError {
            status: error.status,
            message: error.message,
        })?;
        if !exports.is_obj_type(ObjType::Table) {
            return Err(ModuleError::module(
                "Module did not return an exports table",
            ));
        }
        Ok(exports)
    }

    fn load_runtime_module(
        &mut self,
        key: &str,
        cache: &mut ModuleCache,
    ) -> Result<Value, ModuleError> {
        validate_module_path(key).map_err(|(status, message)| ModuleError { status, message })?;
        if let Some((open, ud)) = self.native_modules.get(key).copied() {
            let mut exports = Value::NIL;
            let frame = self.logical_module_frame(key);
            let pushed = frame.is_some();
            if let Some(frame) = frame {
                self.module_frames.push(frame);
            }
            // SAFETY: The opener pointer belongs to the host and the exports slot is valid.
            let status = unsafe { open(self as *mut ElaraState, ud, &mut exports) };
            if pushed {
                self.module_frames.pop();
            }
            let status: ElaraStatus = status.into();
            if status == ElaraStatus::Ok {
                if !exports.is_obj_type(ObjType::Table) {
                    return Err(ModuleError::module(
                        "Module did not return an exports table",
                    ));
                }
                return Ok(exports);
            }
            let pending = self.pending_error.take();
            let message = pending
                .map(module_error_payload_text)
                .filter(|message| !message.is_empty())
                .or_else(|| {
                    let message = self.last_error_message();
                    (!message.is_empty()).then_some(message)
                })
                .unwrap_or_else(|| format!("Native library failed to open: '{key}'"));
            return Err(ModuleError { status, message });
        }
        if let Some(callback) = self.module_loader {
            let key_c =
                CString::new(key).map_err(|_| ModuleError::module("Invalid module specifier"))?;
            let mut out_bytes: *const u8 = core::ptr::null();
            let mut out_len = 0usize;
            let mut out_is_bytecode = false;
            // SAFETY: The callback and key pointer are valid for this call.
            let status = unsafe {
                callback(
                    self as *mut ElaraState,
                    key_c.as_ptr(),
                    &mut out_bytes,
                    &mut out_len,
                    &mut out_is_bytecode,
                    self.module_loader_ud,
                )
            };
            let status: ElaraStatus = status.into();
            if status == ElaraStatus::Ok {
                if !out_bytes.is_null() && out_len > 0 {
                    // SAFETY: The callback returned a readable buffer of `out_len` bytes.
                    let bytes = unsafe { core::slice::from_raw_parts(out_bytes, out_len) }.to_vec();
                    let frame = self.logical_module_frame(key);
                    return self.load_module_from_bytes(key, &bytes, out_is_bytecode, frame, cache);
                }
            } else {
                let message = self.last_error_message();
                let message = if message.is_empty() {
                    if status == ElaraStatus::ErrModule {
                        format!("Module not found: '{key}'")
                    } else {
                        "Module loading failed".to_string()
                    }
                } else {
                    message
                };
                return Err(ModuleError { status, message });
            }
        }
        if self.capabilities & (crate::vm::ELARA_CAP_SYS_ENV | crate::vm::ELARA_CAP_NATIVE) != 0 {
            let mut directories = Vec::new();
            if let Some(frame) = self.module_frames.last()
                && !frame.search_root.is_empty()
            {
                directories.push(frame.search_root.clone());
            }
            for directory in &self.module_search_dirs {
                if !directories.contains(directory) {
                    directories.push(directory.clone());
                }
            }
            for candidate in candidate_paths(&directories, key, self.capabilities) {
                match candidate.kind {
                    ModuleCandidateKind::Native => {
                        if std::fs::metadata(&candidate.path).is_ok() {
                            return Err(ModuleError::module(format!(
                                "Native library failed to open: '{key}'"
                            )));
                        }
                    }
                    ModuleCandidateKind::Bytecode | ModuleCandidateKind::Source => {
                        let Ok(bytes) = std::fs::read(&candidate.path) else {
                            continue;
                        };
                        let rel_dir = if candidate.is_init {
                            key.to_string()
                        } else {
                            parent_logical_key(key)
                        };
                        let frame = Some(LoadFrame::new(candidate.search_root, rel_dir));
                        return self.load_module_from_bytes(
                            key,
                            &bytes,
                            candidate.kind == ModuleCandidateKind::Bytecode,
                            frame,
                            cache,
                        );
                    }
                }
            }
        }
        Err(ModuleError::not_found(key))
    }
}
