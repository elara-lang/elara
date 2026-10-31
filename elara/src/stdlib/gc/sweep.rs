use core::mem::size_of;

use crate::compiler::{Instruction, LineRun, ObjProto, UpvalDesc};
use crate::types::ObjTypeInfo;
use crate::value::{
    FieldDesc, GcHeader, MapEntry, ObjArray, ObjBoxedI64, ObjEnum, ObjEnumType, ObjString,
    ObjStruct, ObjStructType, ObjTable, ObjTuple, ObjType, ObjUserdata, Value, VariantDesc,
};
use crate::vm::{CallFrame, ObjClosure, ObjFiber, ObjNativeFn, ObjUpvalue};

use super::GcContext;

pub(super) fn is_sweepable(object_type: ObjType) -> bool {
    matches!(
        object_type,
        ObjType::String
            | ObjType::Array
            | ObjType::Table
            | ObjType::Tuple
            | ObjType::BoxedI64
            | ObjType::StructType
            | ObjType::EnumType
            | ObjType::Struct
            | ObjType::Enum
            | ObjType::Fiber
            | ObjType::Closure
            | ObjType::Upvalue
            | ObjType::Proto
            | ObjType::NativeFn
            | ObjType::Userdata
            | ObjType::TypeInfo
    )
}

pub(super) fn free_object(context: &mut GcContext<'_>, header: *mut GcHeader) {
    // SAFETY: `header` is an unlinked unreachable object with a valid layout
    // for its object type; auxiliary buffers were allocated by `context.alloc`.
    unsafe {
        match (*header).obj_type {
            ObjType::String => {
                let string = header.cast::<ObjString>();
                if (*string).is_interned() {
                    context.pool.remove_string(string);
                }
                let total = ObjString::alloc_size((*string).byte_len as usize);
                context.alloc.free_bytes(header.cast::<u8>(), total);
            }
            ObjType::Array => {
                let array = &*header.cast::<ObjArray>();
                if !array.data.is_null() {
                    let bytes = array.capacity as usize * size_of::<Value>();
                    context.alloc.free_bytes(array.data.cast::<u8>(), bytes);
                }
                context
                    .alloc
                    .free_bytes(header.cast::<u8>(), size_of::<ObjArray>());
            }
            ObjType::Table => {
                let table = &*header.cast::<ObjTable>();
                if !table.entries.is_null() {
                    let bytes = (table.mask as usize + 1) * size_of::<MapEntry>();
                    context.alloc.free_bytes(table.entries.cast::<u8>(), bytes);
                }
                context
                    .alloc
                    .free_bytes(header.cast::<u8>(), size_of::<ObjTable>());
            }
            ObjType::Tuple => {
                let tuple = &*header.cast::<ObjTuple>();
                let total = ObjTuple::alloc_size(tuple.len as usize);
                context.alloc.free_bytes(header.cast::<u8>(), total);
            }
            ObjType::BoxedI64 => {
                context
                    .alloc
                    .free_bytes(header.cast::<u8>(), size_of::<ObjBoxedI64>());
            }
            ObjType::StructType => {
                let descriptor = &*header.cast::<ObjStructType>();
                if !descriptor.fields.is_null() {
                    let bytes = descriptor.field_count as usize * size_of::<FieldDesc>();
                    context
                        .alloc
                        .free_bytes(descriptor.fields.cast::<u8>(), bytes);
                }
                context
                    .alloc
                    .free_bytes(header.cast::<u8>(), size_of::<ObjStructType>());
            }
            ObjType::EnumType => {
                let descriptor = &*header.cast::<ObjEnumType>();
                if !descriptor.variants.is_null() {
                    for index in 0..descriptor.variant_count as usize {
                        let variant = &*descriptor.variants.add(index);
                        if !variant.fields.is_null() {
                            let bytes = variant.field_count as usize * size_of::<FieldDesc>();
                            context.alloc.free_bytes(variant.fields.cast::<u8>(), bytes);
                        }
                    }
                    let bytes = descriptor.variant_count as usize * size_of::<VariantDesc>();
                    context
                        .alloc
                        .free_bytes(descriptor.variants.cast::<u8>(), bytes);
                }
                context
                    .alloc
                    .free_bytes(header.cast::<u8>(), size_of::<ObjEnumType>());
            }
            ObjType::Struct => {
                let instance = &*header.cast::<ObjStruct>();
                let field_count = if instance.ty.is_null() {
                    0
                } else {
                    (*instance.ty).field_count as usize
                };
                let total = ObjStruct::alloc_size(field_count);
                context.alloc.free_bytes(header.cast::<u8>(), total);
            }
            ObjType::Enum => {
                let instance = &*header.cast::<ObjEnum>();
                let field_count = if instance.ty.is_null() {
                    0
                } else {
                    (*instance.ty).variant_field_count(instance.variant)
                };
                let total = ObjEnum::alloc_size(field_count);
                context.alloc.free_bytes(header.cast::<u8>(), total);
            }
            ObjType::Fiber => {
                let fiber = &*header.cast::<ObjFiber>();
                if !fiber.stack.is_null() {
                    let bytes = fiber.stack_capacity as usize * size_of::<Value>();
                    context.alloc.free_bytes(fiber.stack.cast::<u8>(), bytes);
                }
                if !fiber.frames.is_null() {
                    let bytes = fiber.frame_capacity as usize * size_of::<CallFrame>();
                    context.alloc.free_bytes(fiber.frames.cast::<u8>(), bytes);
                }
                context
                    .alloc
                    .free_bytes(header.cast::<u8>(), size_of::<ObjFiber>());
            }
            ObjType::Closure => {
                let closure = &*header.cast::<ObjClosure>();
                if !closure.upvalues.is_null() {
                    let bytes = closure.upvalue_count as usize * size_of::<*mut ObjUpvalue>();
                    context
                        .alloc
                        .free_bytes(closure.upvalues.cast::<u8>(), bytes);
                }
                context
                    .alloc
                    .free_bytes(header.cast::<u8>(), size_of::<ObjClosure>());
            }
            ObjType::Upvalue => {
                context
                    .alloc
                    .free_bytes(header.cast::<u8>(), size_of::<ObjUpvalue>());
            }
            ObjType::Proto => {
                let proto = &*header.cast::<ObjProto>();
                if !proto.code.is_null() {
                    let bytes = proto.code_capacity as usize * size_of::<Instruction>();
                    context.alloc.free_bytes(proto.code.cast::<u8>(), bytes);
                }
                if !proto.ic_slots.is_null() {
                    let bytes = proto.code_capacity as usize * size_of::<u32>();
                    context.alloc.free_bytes(proto.ic_slots.cast::<u8>(), bytes);
                }
                if !proto.constants.is_null() {
                    let bytes = proto.const_capacity as usize * size_of::<Value>();
                    context
                        .alloc
                        .free_bytes(proto.constants.cast::<u8>(), bytes);
                }
                if !proto.protos.is_null() {
                    let bytes = proto.proto_capacity as usize * size_of::<*mut ObjProto>();
                    context.alloc.free_bytes(proto.protos.cast::<u8>(), bytes);
                }
                if !proto.upvalues.is_null() {
                    let bytes = proto.upvalue_count as usize * size_of::<UpvalDesc>();
                    context.alloc.free_bytes(proto.upvalues.cast::<u8>(), bytes);
                }
                if !proto.line_runs.is_null() {
                    let bytes = proto.line_run_capacity as usize * size_of::<LineRun>();
                    context
                        .alloc
                        .free_bytes(proto.line_runs.cast::<u8>(), bytes);
                }
                context
                    .alloc
                    .free_bytes(header.cast::<u8>(), size_of::<ObjProto>());
            }
            ObjType::NativeFn => {
                context
                    .alloc
                    .free_bytes(header.cast::<u8>(), size_of::<ObjNativeFn>());
            }
            ObjType::Userdata => {
                let userdata = &*header.cast::<ObjUserdata>();
                if let Some(finalize) = userdata.descriptor.finalize {
                    // SAFETY: `payload` owns `size` bytes until freed below.
                    finalize(userdata.payload, userdata.size);
                }
                if !userdata.payload.is_null() && userdata.size > 0 {
                    context.alloc.free_bytes(userdata.payload, userdata.size);
                }
                context
                    .alloc
                    .free_bytes(header.cast::<u8>(), size_of::<ObjUserdata>());
            }
            ObjType::TypeInfo => {
                let info = &*header.cast::<ObjTypeInfo>();
                if !info.tuple_elements.is_null() {
                    let bytes = info.tuple_arity as usize * size_of::<*mut ObjTypeInfo>();
                    context
                        .alloc
                        .free_bytes(info.tuple_elements.cast::<u8>(), bytes);
                }
                context
                    .alloc
                    .free_bytes(header.cast::<u8>(), size_of::<ObjTypeInfo>());
            }
        }
    }
}
