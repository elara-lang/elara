use core::mem::size_of;
use core::ptr::{NonNull, null_mut};

use crate::compiler::bytecode::{
    BuiltinTypeTag, BytecodeConstant, BytecodeProto, BytecodeType, BytecodeTypeTable,
};
use crate::compiler::{Instruction, LineRun, ObjProto, UpvalDesc};
use crate::gc::GcAllocator;
use crate::status::ElaraStatus;
use crate::types::{ObjTypeInfo, TypeRef, TypeTag};
use crate::value::{
    FieldDesc, GcHeader, InternPool, ObjBoxedI64, ObjEnumType, ObjString, ObjStructType, ObjType,
    TypeInfo, Value, VariantDesc, val_from_i64,
};
use crate::vm::ObjClosure;

use super::{VerifyError, verify_and_decode};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadError {
    pub status: ElaraStatus,
    pub message: String,
}

impl LoadError {
    fn verify(error: VerifyError) -> Self {
        Self {
            status: ElaraStatus::ErrVerify,
            message: format!("Verify error: {}", error.message),
        }
    }

    fn oom() -> Self {
        Self {
            status: ElaraStatus::ErrOom,
            message: "Out of memory".to_string(),
        }
    }

    fn invalid_type() -> Self {
        Self {
            status: ElaraStatus::ErrVerify,
            message: "Verify error: Recursive type reference".to_string(),
        }
    }
}

struct Loader<'a> {
    alloc: &'a mut GcAllocator,
    all_objects: &'a mut *mut GcHeader,
    pool: &'a mut InternPool,
    gc_color: u8,
    struct_types: Vec<*mut ObjStructType>,
    enum_types: Vec<*mut ObjEnumType>,
    type_infos: Vec<*mut ObjTypeInfo>,
}

pub fn load_bytecode(
    bytes: &[u8],
    alloc: &mut GcAllocator,
    all_objects: &mut *mut GcHeader,
    pool: &mut InternPool,
    gc_color: u8,
) -> Result<Value, LoadError> {
    let verified = verify_and_decode(bytes).map_err(LoadError::verify)?;
    let mut loader = Loader {
        alloc,
        all_objects,
        pool,
        gc_color,
        struct_types: vec![null_mut(); verified.types.types.len()],
        enum_types: vec![null_mut(); verified.types.types.len()],
        type_infos: vec![null_mut(); verified.types.types.len()],
    };
    loader.materialize(&verified.types, &verified.root)
}

impl Loader<'_> {
    fn alloc_bytes(&mut self, bytes: usize) -> Result<*mut u8, LoadError> {
        if bytes == 0 {
            return Ok(null_mut());
        }
        let raw = self.alloc.alloc_bytes(bytes).ok_or_else(LoadError::oom)?;
        Ok(raw.as_ptr())
    }

    fn intern_string(&mut self, bytes: &[u8]) -> Result<*mut ObjString, LoadError> {
        let alloc = &mut *self.alloc;
        let all_objects = &mut *self.all_objects;
        let pool = &mut *self.pool;
        pool.new_string(alloc, all_objects, self.gc_color, bytes)
            .map(NonNull::as_ptr)
            .ok_or_else(LoadError::oom)
    }

    fn intern_value(&mut self, bytes: &[u8]) -> Result<Value, LoadError> {
        let pointer = self.intern_string(bytes)?;
        Ok(Value::from_obj(
            NonNull::new(pointer.cast::<GcHeader>()).expect("non-null"),
            ObjType::String,
        ))
    }

    fn optional_name_ptr(&mut self, name: &str) -> Result<*mut ObjString, LoadError> {
        if name.is_empty() {
            Ok(null_mut())
        } else {
            self.intern_string(name.as_bytes())
        }
    }

    fn materialize(
        &mut self,
        types: &BytecodeTypeTable,
        root: &BytecodeProto,
    ) -> Result<Value, LoadError> {
        self.materialize_descriptors(types)?;
        self.materialize_type_infos(types)?;
        self.patch_field_types(types)?;
        let proto = self.materialize_proto(root)?;
        // SAFETY: `proto` is a live ObjProto allocated above.
        let Some(closure) =
            (unsafe { ObjClosure::allocate(self.alloc, self.all_objects, self.gc_color, proto) })
        else {
            return Err(LoadError::oom());
        };
        Ok(Value::from_obj(
            NonNull::new(closure.cast::<GcHeader>()).expect("non-null"),
            ObjType::Closure,
        ))
    }

    fn materialize_descriptors(&mut self, types: &BytecodeTypeTable) -> Result<(), LoadError> {
        for (index, ty) in types.types.iter().enumerate() {
            match ty {
                BytecodeType::Struct { name, fields } => {
                    let name_ptr = self.intern_string(name.as_bytes())?;
                    let mut field_descs = Vec::with_capacity(fields.len());
                    for field in fields {
                        let field_name = self.intern_string(field.name.as_bytes())?;
                        field_descs.push(FieldDesc::new(field_name, null_mut()));
                    }
                    let Some(descriptor) = ObjStructType::new(
                        self.alloc,
                        self.all_objects,
                        self.gc_color,
                        name_ptr,
                        &field_descs,
                    ) else {
                        return Err(LoadError::oom());
                    };
                    self.struct_types[index] = descriptor.as_ptr();
                }
                BytecodeType::Enum { name, variants } => {
                    let name_ptr = self.intern_string(name.as_bytes())?;
                    let mut variant_descs = Vec::with_capacity(variants.len());
                    for variant in variants {
                        let variant_name = self.intern_string(variant.name.as_bytes())?;
                        let field_count = variant.fields.len();
                        let fields_ptr = if field_count == 0 {
                            null_mut()
                        } else {
                            let bytes = field_count
                                .checked_mul(size_of::<FieldDesc>())
                                .ok_or_else(LoadError::oom)?;
                            let raw = self.alloc_bytes(bytes)?.cast::<FieldDesc>();
                            for (field_index, field) in variant.fields.iter().enumerate() {
                                let field_name = self.intern_string(field.name.as_bytes())?;
                                // SAFETY: `raw` owns `field_count` FieldDesc slots.
                                unsafe {
                                    raw.add(field_index)
                                        .write(FieldDesc::new(field_name, null_mut()));
                                }
                            }
                            raw
                        };
                        variant_descs.push(VariantDesc::new(
                            variant_name,
                            fields_ptr,
                            u16::try_from(field_count).map_err(|_| LoadError::invalid_type())?,
                        ));
                    }
                    let Some(descriptor) = ObjEnumType::new(
                        self.alloc,
                        self.all_objects,
                        self.gc_color,
                        name_ptr,
                        &variant_descs,
                    ) else {
                        return Err(LoadError::oom());
                    };
                    self.enum_types[index] = descriptor.as_ptr();
                }
                BytecodeType::Builtin(_) | BytecodeType::Optional(_) | BytecodeType::Tuple(_) => {}
            }
        }
        Ok(())
    }

    fn type_ref_for_index(
        &self,
        index: u32,
        types: &BytecodeTypeTable,
        visiting: &mut Vec<u32>,
    ) -> Result<TypeRef, LoadError> {
        if visiting.contains(&index) {
            return Err(LoadError::invalid_type());
        }
        let index_usize = index as usize;
        let Some(ty) = types.types.get(index_usize) else {
            return Err(LoadError::invalid_type());
        };
        match ty {
            BytecodeType::Builtin(tag) => Ok(TypeRef::builtin(builtin_tag(*tag))),
            BytecodeType::Optional(element) => {
                visiting.push(index);
                let inner = self.type_ref_for_index(*element, types, visiting)?;
                visiting.pop();
                Ok(inner.optional())
            }
            BytecodeType::Tuple(elements) => {
                visiting.push(index);
                let mut resolved = Vec::with_capacity(elements.len());
                for element in elements {
                    resolved.push(self.type_ref_for_index(*element, types, visiting)?);
                }
                visiting.pop();
                Ok(TypeRef::tuple(resolved))
            }
            BytecodeType::Struct { .. } => {
                let pointer = self.struct_types[index_usize];
                if pointer.is_null() {
                    return Err(LoadError::invalid_type());
                }
                Ok(TypeRef::struct_ref(pointer))
            }
            BytecodeType::Enum { .. } => {
                let pointer = self.enum_types[index_usize];
                if pointer.is_null() {
                    return Err(LoadError::invalid_type());
                }
                Ok(TypeRef::enum_ref(pointer))
            }
        }
    }

    fn materialize_type_infos(&mut self, types: &BytecodeTypeTable) -> Result<(), LoadError> {
        for index in 0..types.types.len() {
            let type_ref = self.type_ref_for_index(index as u32, types, &mut Vec::new())?;
            let Some(info) =
                ObjTypeInfo::from_type_ref(self.alloc, self.all_objects, self.gc_color, &type_ref)
            else {
                return Err(LoadError::oom());
            };
            self.type_infos[index] = info.as_ptr();
        }
        Ok(())
    }

    fn patch_field_types(&mut self, types: &BytecodeTypeTable) -> Result<(), LoadError> {
        for (index, ty) in types.types.iter().enumerate() {
            match ty {
                BytecodeType::Struct { fields, .. } => {
                    let descriptor = self.struct_types[index];
                    let descriptor_fields = unsafe { (*descriptor).fields };
                    if descriptor_fields.is_null() {
                        continue;
                    }
                    for (field_index, field) in fields.iter().enumerate() {
                        let type_info = *self
                            .type_infos
                            .get(field.type_index as usize)
                            .ok_or_else(LoadError::invalid_type)?;
                        // SAFETY: `descriptor_fields` owns `fields.len()` FieldDesc slots.
                        unsafe {
                            (*descriptor_fields.add(field_index)).ty =
                                compact_type_info_ptr(type_info);
                        }
                    }
                }
                BytecodeType::Enum { variants, .. } => {
                    let descriptor = self.enum_types[index];
                    let descriptor_variants = unsafe { (*descriptor).variants };
                    if descriptor_variants.is_null() {
                        continue;
                    }
                    for (variant_index, variant) in variants.iter().enumerate() {
                        let descriptor_variant =
                            unsafe { &*descriptor_variants.add(variant_index) };
                        if descriptor_variant.fields.is_null() {
                            continue;
                        }
                        for (field_index, field) in variant.fields.iter().enumerate() {
                            let type_info = *self
                                .type_infos
                                .get(field.type_index as usize)
                                .ok_or_else(LoadError::invalid_type)?;
                            // SAFETY: The variant owns `fields.len()` FieldDesc slots.
                            unsafe {
                                (*descriptor_variant.fields.add(field_index)).ty =
                                    compact_type_info_ptr(type_info);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn materialize_constant(&mut self, constant: &BytecodeConstant) -> Result<Value, LoadError> {
        match constant {
            BytecodeConstant::Nil => Ok(Value::NIL),
            BytecodeConstant::Bool(value) => Ok(Value::from_bool(*value)),
            BytecodeConstant::Int(value) => {
                let alloc = &mut *self.alloc;
                let all_objects = &mut *self.all_objects;
                let gc_color = self.gc_color;
                val_from_i64(*value, || {
                    let raw = alloc.alloc_bytes(size_of::<ObjBoxedI64>())?;
                    let pointer = raw.as_ptr().cast::<ObjBoxedI64>();
                    // SAFETY: `raw` is an aligned allocation of size_of::<ObjBoxedI64>().
                    unsafe {
                        pointer.write(ObjBoxedI64::new(*value, gc_color));
                        (*pointer).header.next = *all_objects;
                        *all_objects = pointer.cast::<GcHeader>();
                        Some(NonNull::new_unchecked(pointer.cast::<GcHeader>()))
                    }
                })
                .ok_or_else(LoadError::oom)
            }
            BytecodeConstant::Float(value) => Ok(Value::from_f64(*value)),
            BytecodeConstant::String(value) => self.intern_value(value.as_bytes()),
            BytecodeConstant::Type(index) => {
                let index = *index as usize;
                if let Some(pointer) = self.struct_types.get(index).copied()
                    && !pointer.is_null()
                {
                    return Ok(Value::from_obj(
                        NonNull::new(pointer.cast::<GcHeader>()).expect("non-null"),
                        ObjType::StructType,
                    ));
                }
                if let Some(pointer) = self.enum_types.get(index).copied()
                    && !pointer.is_null()
                {
                    return Ok(Value::from_obj(
                        NonNull::new(pointer.cast::<GcHeader>()).expect("non-null"),
                        ObjType::EnumType,
                    ));
                }
                let pointer = *self
                    .type_infos
                    .get(index)
                    .ok_or_else(LoadError::invalid_type)?;
                Ok(Value::from_obj(
                    NonNull::new(pointer.cast::<GcHeader>()).expect("non-null"),
                    ObjType::TypeInfo,
                ))
            }
        }
    }

    fn materialize_proto(&mut self, proto: &BytecodeProto) -> Result<*mut ObjProto, LoadError> {
        let mut children = Vec::with_capacity(proto.children.len());
        for child in &proto.children {
            children.push(self.materialize_proto(child)?);
        }
        let code_count = proto.code.len();
        let code = self.alloc_bytes(
            code_count
                .checked_mul(size_of::<Instruction>())
                .ok_or_else(LoadError::oom)?,
        )?;
        let code_ptr = code.cast::<Instruction>();
        for (index, word) in proto.code.iter().enumerate() {
            // SAFETY: `code_ptr` owns `code_count` Instruction slots.
            unsafe {
                code_ptr.add(index).write(Instruction(*word));
            }
        }
        let ic_bytes = code_count
            .checked_mul(size_of::<u32>())
            .ok_or_else(LoadError::oom)?;
        let ic_slots = self.alloc_bytes(ic_bytes)?.cast::<u32>();
        for index in 0..code_count {
            // SAFETY: `ic_slots` owns `code_count` u32 slots.
            unsafe {
                ic_slots.add(index).write(u32::MAX);
            }
        }
        let const_count = proto.constants.len();
        let constants_ptr = if const_count == 0 {
            null_mut()
        } else {
            let bytes = const_count
                .checked_mul(size_of::<Value>())
                .ok_or_else(LoadError::oom)?;
            let raw = self.alloc_bytes(bytes)?.cast::<Value>();
            for (index, constant) in proto.constants.iter().enumerate() {
                let value = self.materialize_constant(constant)?;
                // SAFETY: `raw` owns `const_count` Value slots.
                unsafe {
                    raw.add(index).write(value);
                }
            }
            raw
        };
        let upvalue_count = proto.upvalues.len();
        let upvalues_ptr = if upvalue_count == 0 {
            null_mut()
        } else {
            let bytes = upvalue_count
                .checked_mul(size_of::<UpvalDesc>())
                .ok_or_else(LoadError::oom)?;
            let raw = self.alloc_bytes(bytes)?.cast::<UpvalDesc>();
            for (index, upvalue) in proto.upvalues.iter().enumerate() {
                // SAFETY: `raw` owns `upvalue_count` UpvalDesc slots.
                unsafe {
                    raw.add(index).write(UpvalDesc {
                        index: upvalue.index,
                        is_local: upvalue.is_local,
                        is_const: upvalue.is_const,
                        reserved: upvalue.reserved,
                    });
                }
            }
            raw
        };
        let line_count = proto.line_runs.len();
        let line_runs_ptr = if line_count == 0 {
            null_mut()
        } else {
            let bytes = line_count
                .checked_mul(size_of::<LineRun>())
                .ok_or_else(LoadError::oom)?;
            let raw = self.alloc_bytes(bytes)?.cast::<LineRun>();
            for (index, run) in proto.line_runs.iter().enumerate() {
                // SAFETY: `raw` owns `line_count` LineRun slots.
                unsafe {
                    raw.add(index).write(LineRun {
                        line: run.line,
                        count: run.count,
                    });
                }
            }
            raw
        };
        let proto_count = children.len();
        let protos_ptr = if proto_count == 0 {
            null_mut()
        } else {
            let bytes = proto_count
                .checked_mul(size_of::<*mut ObjProto>())
                .ok_or_else(LoadError::oom)?;
            let raw = self.alloc_bytes(bytes)?.cast::<*mut ObjProto>();
            for (index, child) in children.iter().enumerate() {
                // SAFETY: `raw` owns `proto_count` prototype pointer slots.
                unsafe {
                    raw.add(index).write(*child);
                }
            }
            raw
        };
        let source_name = self.optional_name_ptr(&proto.source_name)?;
        let name = self.optional_name_ptr(&proto.name)?;
        let header = self.alloc_bytes(size_of::<ObjProto>())?.cast::<ObjProto>();
        // SAFETY: `header` is an aligned allocation of size_of::<ObjProto>().
        unsafe {
            header.write(ObjProto {
                header: GcHeader::new(ObjType::Proto, self.gc_color),
                code: code_ptr,
                ic_slots,
                constants: constants_ptr,
                protos: protos_ptr,
                upvalues: upvalues_ptr,
                line_runs: line_runs_ptr,
                source_name,
                name,
                code_count: code_count as u32,
                code_capacity: code_count as u32,
                line_run_count: line_count as u32,
                line_run_capacity: line_count as u32,
                const_count: const_count as u16,
                const_capacity: const_count as u16,
                proto_count: proto_count as u16,
                proto_capacity: proto_count as u16,
                num_params: proto.num_params,
                is_vararg: proto.is_vararg,
                max_stack_size: proto.max_stack_size,
                upvalue_count: upvalue_count as u8,
                flags: proto.flags,
            });
            (*header).header.next = *self.all_objects;
            *self.all_objects = header.cast::<GcHeader>();
        }
        Ok(header)
    }
}

fn compact_type_info_ptr(info: *mut ObjTypeInfo) -> *mut TypeInfo {
    // SAFETY: `info` is a live ObjTypeInfo; its `tag`/`optional`/`reserved`
    // fields layout matches the compact TypeInfo view.
    unsafe { core::ptr::addr_of_mut!((*info).tag).cast::<TypeInfo>() }
}

fn builtin_tag(tag: BuiltinTypeTag) -> TypeTag {
    match tag {
        BuiltinTypeTag::Any => TypeTag::Any,
        BuiltinTypeTag::Nil => TypeTag::Nil,
        BuiltinTypeTag::Bool => TypeTag::Bool,
        BuiltinTypeTag::Int => TypeTag::Int,
        BuiltinTypeTag::Float => TypeTag::Float,
        BuiltinTypeTag::String => TypeTag::String,
        BuiltinTypeTag::Array => TypeTag::Array,
        BuiltinTypeTag::Table => TypeTag::Table,
        BuiltinTypeTag::Function => TypeTag::Function,
        BuiltinTypeTag::Fiber => TypeTag::Fiber,
        BuiltinTypeTag::Userdata => TypeTag::Userdata,
    }
}
