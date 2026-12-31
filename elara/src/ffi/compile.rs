use core::ptr::NonNull;
use core::slice;
use std::ffi::CString;

use crate::compiler::bytecode::{
    BytecodeConstant, BytecodeExportKind, BytecodeLineRun, BytecodeProto, BytecodeType,
    BytecodeTypeTable, BytecodeUpvalue, encode_container, encode_module_payload,
    encode_module_tables,
};
use crate::compiler::{
    CompileError, CompiledModule, LoadFrame, LoadedModule, ModuleInterface, ModuleLoader,
    ModuleSource, ModuleSpecifier, ModuleValueKind, ObjProto, ProtoContext,
    classify_module_specifier, compile_source_with_loader_frame, emit_module_sequence,
    parent_logical_key,
};
use crate::ffi::state::ElaraState;
use crate::library::{ModuleCandidateKind, candidate_paths};
use crate::status::ElaraStatus;
use crate::value::{GcHeader, ObjEnumType, ObjString, ObjStructType, ObjType, Value};
use crate::vm::{ObjClosure, verify_and_decode};

struct FfiCompileLoader {
    state: *mut ElaraState,
}

pub(crate) fn validate_module_path(specifier: &str) -> Result<(), (ElaraStatus, String)> {
    match classify_module_specifier(specifier) {
        Ok(ModuleSpecifier::Logical(_)) => Ok(()),
        Ok(ModuleSpecifier::Relative(_)) => Err((
            ElaraStatus::ErrModule,
            "Relative import requires a file anchor".to_string(),
        )),
        Err(error) => Err((error.status, error.message)),
    }
}

pub(crate) fn entry_frame(state: &ElaraState) -> Option<LoadFrame> {
    state.module_anchor.as_ref().map(LoadFrame::entry)
}

fn logical_frame(state: &ElaraState, key: &str) -> Option<LoadFrame> {
    state
        .module_anchor
        .as_ref()
        .map(|anchor| LoadFrame::new(anchor.clone(), parent_logical_key(key)))
}

fn loader_error(status: ElaraStatus, message: impl Into<String>) -> CompileError {
    CompileError {
        status,
        message: message.into(),
        line: 1,
        column: 1,
    }
}

fn bytecode_error(error: crate::compiler::bytecode::BytecodeError) -> CompileError {
    CompileError {
        status: ElaraStatus::ErrSyntax,
        message: error.message,
        line: 1,
        column: 1,
    }
}

fn verified_interface_to_module_interface(
    verified: &crate::vm::verify::VerifiedBytecode,
) -> ModuleInterface {
    let mut interface = ModuleInterface::default();
    for export in &verified.interface.exports {
        match export.kind {
            BytecodeExportKind::Value => {
                interface
                    .values
                    .insert(export.name.clone(), ModuleValueKind::Let);
            }
            BytecodeExportKind::Type(_) => {
                interface.exported_types.insert(export.name.clone());
            }
        }
    }
    interface
}

impl ModuleLoader for FfiCompileLoader {
    fn load(&mut self, key: &str) -> Result<Option<ModuleSource>, CompileError> {
        Ok(self.load_with_frame(key, None)?.map(|loaded| loaded.source))
    }

    fn load_with_frame(
        &mut self,
        key: &str,
        search_root: Option<&str>,
    ) -> Result<Option<LoadedModule>, CompileError> {
        validate_module_path(key).map_err(|(status, message)| loader_error(status, message))?;
        // SAFETY: The state pointer is valid for the duration of compilation.
        let state = unsafe { &mut *self.state };
        if state.native_modules.contains_key(key) {
            return Ok(Some(LoadedModule {
                source: ModuleSource::Native,
                frame: logical_frame(state, key),
            }));
        }
        if let Some(callback) = state.module_loader {
            let key_c = CString::new(key)
                .map_err(|_| loader_error(ElaraStatus::ErrModule, "Invalid module specifier"))?;
            let mut out_bytes: *const u8 = core::ptr::null();
            let mut out_len = 0usize;
            let mut out_is_bytecode = false;
            state.clear_host_callback_error();
            // SAFETY: The callback and key pointer are valid for this call.
            let status = unsafe {
                callback(
                    state as *mut ElaraState,
                    key_c.as_ptr(),
                    &mut out_bytes,
                    &mut out_len,
                    &mut out_is_bytecode,
                    state.module_loader_ud,
                )
            };
            let status: ElaraStatus = status.into();
            if status == ElaraStatus::Ok {
                if !out_bytes.is_null() && out_len > 0 {
                    // SAFETY: The callback returned a readable buffer of `out_len` bytes.
                    let bytes = unsafe { slice::from_raw_parts(out_bytes, out_len) }.to_vec();
                    let source = if out_is_bytecode {
                        let verified = verify_and_decode(&bytes).map_err(|error| {
                            loader_error(
                                ElaraStatus::ErrVerify,
                                format!("Verify error: {}", error.message),
                            )
                        })?;
                        ModuleSource::Bytecode(verified_interface_to_module_interface(&verified))
                    } else {
                        ModuleSource::Source(String::from_utf8_lossy(&bytes).into_owned())
                    };
                    return Ok(Some(LoadedModule {
                        source,
                        frame: logical_frame(state, key),
                    }));
                }
            } else {
                let message = state.take_host_callback_error_message().unwrap_or_else(|| {
                    if status == ElaraStatus::ErrModule {
                        format!("Module not found: '{key}'")
                    } else {
                        "Module loading failed".to_string()
                    }
                });
                return Err(loader_error(status, message));
            }
        }
        if state.capabilities & (crate::vm::ELARA_CAP_SYS_ENV | crate::vm::ELARA_CAP_NATIVE) != 0 {
            let directories: Vec<String> = match search_root {
                Some(root) => vec![root.to_string()],
                None => state.module_search_dirs.clone(),
            };
            for candidate in candidate_paths(&directories, key, state.capabilities) {
                match candidate.kind {
                    ModuleCandidateKind::Native => {
                        if std::fs::metadata(&candidate.path).is_ok() {
                            return Ok(Some(LoadedModule {
                                source: ModuleSource::Native,
                                frame: logical_frame(state, key),
                            }));
                        }
                    }
                    ModuleCandidateKind::Bytecode | ModuleCandidateKind::Source => {
                        let Ok(bytes) = std::fs::read(&candidate.path) else {
                            continue;
                        };
                        let source = if candidate.kind == ModuleCandidateKind::Bytecode {
                            let verified = verify_and_decode(&bytes).map_err(|error| {
                                loader_error(
                                    ElaraStatus::ErrVerify,
                                    format!("Verify error: {}", error.message),
                                )
                            })?;
                            ModuleSource::Bytecode(verified_interface_to_module_interface(
                                &verified,
                            ))
                        } else {
                            ModuleSource::Source(String::from_utf8_lossy(&bytes).into_owned())
                        };
                        let rel_dir = if candidate.is_init {
                            key.to_string()
                        } else {
                            parent_logical_key(key)
                        };
                        return Ok(Some(LoadedModule {
                            source,
                            frame: Some(LoadFrame::new(candidate.search_root, rel_dir)),
                        }));
                    }
                }
            }
        }
        Ok(None)
    }
}

pub fn compile_source_to_proto(
    state: &mut ElaraState,
    name: &str,
    source: &str,
    frame: Option<LoadFrame>,
) -> Result<(CompiledModule, *mut ObjProto), CompileError> {
    let loader_state = state as *mut ElaraState;
    let mut loader = FfiCompileLoader {
        state: loader_state,
    };
    let compiled = compile_source_with_loader_frame(source, &mut loader, frame)?;
    let mut context = ProtoContext::new(
        &mut state.alloc,
        &mut state.all_objects,
        &mut state.pool,
        state.gc_color,
    );
    let proto = emit_module_sequence(&compiled, &mut context)?;
    let source_name = {
        let alloc = &mut *context.alloc;
        let all_objects = &mut *context.all_objects;
        let pool = &mut *context.pool;
        pool.new_string(alloc, all_objects, context.gc_color, name.as_bytes())
            .map(|string| string.as_ptr())
    };
    let Some(source_name) = source_name else {
        return Err(CompileError {
            status: ElaraStatus::ErrOom,
            message: "Out of memory".to_string(),
            line: 1,
            column: 1,
        });
    };
    // SAFETY: `proto` is a live prototype allocated by the context above.
    unsafe {
        (*proto).source_name = source_name;
    }
    Ok((compiled, proto))
}

pub(crate) fn encode_compiled_module(
    compiled: &CompiledModule,
    proto: *mut ObjProto,
) -> Result<Vec<u8>, CompileError> {
    encode_compiled_module_raw(compiled, proto, false)
}

pub fn encode_compiled_module_with_options(
    compiled: &CompiledModule,
    proto: &ObjProto,
    strip_debug_info: bool,
) -> Result<Vec<u8>, CompileError> {
    let pointer = (proto as *const ObjProto).cast_mut();
    encode_compiled_module_raw(compiled, pointer, strip_debug_info)
}

fn encode_compiled_module_raw(
    compiled: &CompiledModule,
    proto: *mut ObjProto,
    strip_debug_info: bool,
) -> Result<Vec<u8>, CompileError> {
    let (types, interface) = encode_module_tables(&compiled.interface).map_err(bytecode_error)?;
    // SAFETY: `proto` is a live prototype built for `compiled`.
    let bytecode_proto = unsafe { proto_to_bytecode(proto, &types)? };
    let payload = encode_module_payload(&types, &interface, &bytecode_proto, strip_debug_info)
        .map_err(bytecode_error)?;
    let flags = if strip_debug_info {
        crate::compiler::bytecode::FLAG_STRIP_DEBUG_INFO
    } else {
        0
    };
    Ok(encode_container(&payload, flags))
}

unsafe fn proto_to_bytecode(
    proto: *mut ObjProto,
    types: &BytecodeTypeTable,
) -> Result<BytecodeProto, CompileError> {
    // SAFETY: Callers pass a live ObjProto pointer.
    let proto = unsafe { &*proto };
    let code = if proto.code.is_null() || proto.code_count == 0 {
        Vec::new()
    } else {
        // SAFETY: `code` owns `code_count` Instruction slots.
        unsafe { slice::from_raw_parts(proto.code, proto.code_count as usize) }
            .iter()
            .map(|instruction| instruction.0)
            .collect()
    };
    let mut constants = Vec::with_capacity(proto.const_count as usize);
    if !proto.constants.is_null() {
        for index in 0..proto.const_count as usize {
            // SAFETY: `index < const_count` and constants owns that many values.
            let value = unsafe { *proto.constants.add(index) };
            constants.push(proto_constant(value, types)?);
        }
    }
    let mut upvalues = Vec::with_capacity(proto.upvalue_count as usize);
    if !proto.upvalues.is_null() {
        for index in 0..proto.upvalue_count as usize {
            // SAFETY: `index < upvalue_count` and upvalues owns that many descriptors.
            let descriptor = unsafe { *proto.upvalues.add(index) };
            upvalues.push(BytecodeUpvalue {
                index: descriptor.index,
                is_local: descriptor.is_local,
                is_const: descriptor.is_const,
                reserved: descriptor.reserved,
            });
        }
    }
    let mut line_runs = Vec::with_capacity(proto.line_run_count as usize);
    if !proto.line_runs.is_null() {
        for index in 0..proto.line_run_count as usize {
            // SAFETY: `index < line_run_count` and line_runs owns that many runs.
            let run = unsafe { *proto.line_runs.add(index) };
            line_runs.push(BytecodeLineRun {
                line: run.line,
                count: run.count,
            });
        }
    }
    let mut children = Vec::with_capacity(proto.proto_count as usize);
    if !proto.protos.is_null() {
        for index in 0..proto.proto_count as usize {
            // SAFETY: `index < proto_count` and protos owns that many pointers.
            let child = unsafe { *proto.protos.add(index) };
            // SAFETY: Child prototypes are live ObjProto objects.
            children.push(unsafe { proto_to_bytecode(child, types)? });
        }
    }
    Ok(BytecodeProto {
        source_name: proto_string(proto.source_name),
        name: proto_string(proto.name),
        num_params: proto.num_params,
        is_vararg: proto.is_vararg,
        max_stack_size: proto.max_stack_size,
        flags: proto.flags,
        code,
        constants,
        upvalues,
        line_runs,
        children,
    })
}

fn proto_string(pointer: *mut ObjString) -> String {
    if pointer.is_null() {
        return String::new();
    }
    // SAFETY: A non-null prototype name points to a live ObjString.
    let bytes = unsafe { (*pointer).as_bytes() };
    String::from_utf8_lossy(bytes).into_owned()
}

fn proto_constant(
    value: Value,
    types: &BytecodeTypeTable,
) -> Result<BytecodeConstant, CompileError> {
    if value.is_nil() {
        return Ok(BytecodeConstant::Nil);
    }
    if value.is_bool() {
        return Ok(BytecodeConstant::Bool(value.as_bool()));
    }
    if let Some(integer) = value.to_i64() {
        return Ok(BytecodeConstant::Int(integer));
    }
    if value.is_float() {
        return Ok(BytecodeConstant::Float(value.as_f64()));
    }
    if value.is_obj_type(ObjType::String) {
        return Ok(BytecodeConstant::String(proto_string(
            value.as_obj().cast::<ObjString>(),
        )));
    }
    if value.is_obj_type(ObjType::StructType) {
        let name = proto_string(unsafe { (*value.as_obj().cast::<ObjStructType>()).name });
        return type_constant_index(types, &name);
    }
    if value.is_obj_type(ObjType::EnumType) {
        let name = proto_string(unsafe { (*value.as_obj().cast::<ObjEnumType>()).name });
        return type_constant_index(types, &name);
    }
    Err(loader_error(
        ElaraStatus::ErrSyntax,
        "Unsupported constant in compiled prototype",
    ))
}

fn type_constant_index(
    types: &BytecodeTypeTable,
    name: &str,
) -> Result<BytecodeConstant, CompileError> {
    let Some(index) = types.types.iter().position(|ty| match ty {
        BytecodeType::Struct {
            name: type_name, ..
        }
        | BytecodeType::Enum {
            name: type_name, ..
        } => type_name == name,
        _ => false,
    }) else {
        return Err(loader_error(
            ElaraStatus::ErrSyntax,
            format!("Type constant '{name}' is missing from the module type table"),
        ));
    };
    Ok(BytecodeConstant::Type(index as u32))
}

pub(crate) fn closure_from_proto(
    state: &mut ElaraState,
    proto: *mut ObjProto,
) -> Result<Value, CompileError> {
    // SAFETY: `proto` is a live ObjProto pointer.
    let Some(closure) = (unsafe {
        ObjClosure::allocate(
            &mut state.alloc,
            &mut state.all_objects,
            state.gc_color,
            proto,
        )
    }) else {
        return Err(CompileError {
            status: ElaraStatus::ErrOom,
            message: "Out of memory".to_string(),
            line: 1,
            column: 1,
        });
    };
    Ok(Value::from_obj(
        NonNull::new(closure.cast::<GcHeader>()).expect("non-null"),
        ObjType::Closure,
    ))
}

pub(crate) fn compile_loaded_closure(
    state: &mut ElaraState,
    name: &str,
    source: &str,
    frame: Option<LoadFrame>,
) -> Result<Value, CompileError> {
    let (_compiled, proto) = compile_source_to_proto(state, name, source, frame)?;
    closure_from_proto(state, proto)
}
