use core::mem::size_of;
use std::cell::Cell;

use crate::compiler::{Instruction, LineRun, ObjProto, UpvalDesc};
use crate::gc::{GC_BLACK, GC_FIXED, GC_GRAY};
use crate::types::ObjTypeInfo;
use crate::value::{
    FieldDesc, GcHeader, MapEntry, ObjArray, ObjBoxedI64, ObjEnum, ObjEnumType, ObjString,
    ObjStruct, ObjStructType, ObjTable, ObjTuple, ObjType, ObjUserdata, TABLE_FLAG_WEAK_K,
    TABLE_FLAG_WEAK_V, Value, VariantDesc,
};
use crate::vm::{CallFrame, ObjClosure, ObjFiber, ObjNativeFn, ObjUpvalue};

thread_local! {
    static TRACE_GRAY: Cell<*mut Vec<*mut GcHeader>> =
        const { Cell::new(core::ptr::null_mut()) };
}

fn with_trace_context<R>(gray: &mut Vec<*mut GcHeader>, body: impl FnOnce() -> R) -> R {
    let pointer = gray as *mut Vec<*mut GcHeader>;
    let previous = TRACE_GRAY.with(|slot| slot.replace(pointer));
    let result = body();
    TRACE_GRAY.with(|slot| slot.set(previous));
    result
}

pub(crate) fn mark_value_from_trace(value: Value) {
    TRACE_GRAY.with(|slot| {
        let pointer = slot.get();
        if !pointer.is_null() {
            // SAFETY: The pointer is set only while a marking context is active
            // on this thread and borrows the active gray worklist.
            unsafe {
                mark_value(value, &mut *pointer);
            }
        }
    });
}

pub(super) fn mark_value(value: Value, gray: &mut Vec<*mut GcHeader>) {
    if value.is_obj() {
        mark_header(value.as_obj(), gray);
    }
}

fn mark_compact_type_info(info: *mut crate::value::TypeInfo, gray: &mut Vec<*mut GcHeader>) {
    if info.is_null() {
        return;
    }
    let offset = core::mem::offset_of!(ObjTypeInfo, tag);
    // SAFETY: Compact TypeInfo pointers reference the tag/optional prefix of
    // a live ObjTypeInfo object.
    let header = (info as *mut u8).wrapping_sub(offset).cast::<GcHeader>();
    mark_header(header, gray);
}

pub(super) fn mark_header(header: *mut GcHeader, gray: &mut Vec<*mut GcHeader>) {
    if header.is_null() {
        return;
    }
    // SAFETY: Non-null headers are live GC objects.
    unsafe {
        let color = (*header).gc_color;
        if color == GC_FIXED || color == GC_GRAY || color == GC_BLACK {
            return;
        }
        (*header).gc_color = GC_GRAY;
    }
    gray.push(header);
}

pub(super) fn object_work(header: *mut GcHeader) -> u64 {
    if header.is_null() {
        return 0;
    }
    // SAFETY: Non-null headers are live GC objects.
    unsafe {
        match (*header).obj_type {
            ObjType::String => {
                let string = &*header.cast::<ObjString>();
                ObjString::alloc_size(string.byte_len as usize) as u64
            }
            ObjType::Array => {
                let array = &*header.cast::<ObjArray>();
                size_of::<ObjArray>() as u64 + u64::from(array.capacity) * size_of::<Value>() as u64
            }
            ObjType::Table => {
                let table = &*header.cast::<ObjTable>();
                size_of::<ObjTable>() as u64
                    + if table.entries.is_null() {
                        0
                    } else {
                        (u64::from(table.mask) + 1) * size_of::<MapEntry>() as u64
                    }
            }
            ObjType::Tuple => {
                let tuple = &*header.cast::<ObjTuple>();
                ObjTuple::alloc_size(tuple.len as usize) as u64
            }
            ObjType::Struct => {
                let instance = &*header.cast::<ObjStruct>();
                ObjStruct::alloc_size(instance.field_count()) as u64
            }
            ObjType::Enum => {
                let instance = &*header.cast::<ObjEnum>();
                ObjEnum::alloc_size(instance.field_count()) as u64
            }
            ObjType::StructType => {
                let descriptor = &*header.cast::<ObjStructType>();
                size_of::<ObjStructType>() as u64
                    + u64::from(descriptor.field_count) * size_of::<FieldDesc>() as u64
            }
            ObjType::EnumType => {
                let descriptor = &*header.cast::<ObjEnumType>();
                let mut bytes = size_of::<ObjEnumType>() as u64
                    + u64::from(descriptor.variant_count) * size_of::<VariantDesc>() as u64;
                if !descriptor.variants.is_null() {
                    for index in 0..descriptor.variant_count as usize {
                        let variant = &*descriptor.variants.add(index);
                        bytes += u64::from(variant.field_count) * size_of::<FieldDesc>() as u64;
                    }
                }
                bytes
            }
            ObjType::Fiber => {
                let fiber = &*header.cast::<ObjFiber>();
                size_of::<ObjFiber>() as u64
                    + u64::from(fiber.stack_capacity) * size_of::<Value>() as u64
                    + u64::from(fiber.frame_capacity) * size_of::<CallFrame>() as u64
            }
            ObjType::Closure => {
                let closure = &*header.cast::<ObjClosure>();
                size_of::<ObjClosure>() as u64
                    + u64::from(closure.upvalue_count) * size_of::<*mut ObjUpvalue>() as u64
            }
            ObjType::Proto => {
                let proto = &*header.cast::<ObjProto>();
                size_of::<ObjProto>() as u64
                    + u64::from(proto.code_capacity) * size_of::<Instruction>() as u64
                    + u64::from(proto.code_capacity) * size_of::<u32>() as u64
                    + u64::from(proto.const_capacity) * size_of::<Value>() as u64
                    + u64::from(proto.proto_capacity) * size_of::<*mut ObjProto>() as u64
                    + u64::from(proto.line_run_capacity) * size_of::<LineRun>() as u64
                    + u64::from(proto.upvalue_count) * size_of::<UpvalDesc>() as u64
            }
            ObjType::Upvalue => size_of::<ObjUpvalue>() as u64,
            ObjType::NativeFn => size_of::<ObjNativeFn>() as u64,
            ObjType::BoxedI64 => size_of::<ObjBoxedI64>() as u64,
            ObjType::TypeInfo => {
                let info = &*header.cast::<ObjTypeInfo>();
                size_of::<ObjTypeInfo>() as u64
                    + u64::from(info.tuple_arity) * size_of::<*mut ObjTypeInfo>() as u64
            }
            ObjType::Userdata => {
                let userdata = &*header.cast::<ObjUserdata>();
                (size_of::<ObjUserdata>() + userdata.size) as u64
            }
        }
    }
}

pub(super) fn mark_children(
    header: *mut GcHeader,
    gray: &mut Vec<*mut GcHeader>,
    weak_tables: &mut Vec<*mut ObjTable>,
) {
    // SAFETY: `header` is a live object from the gray worklist.
    unsafe {
        match (*header).obj_type {
            ObjType::Array => {
                let array = &*header.cast::<ObjArray>();
                if !array.data.is_null() {
                    for index in 0..array.len as usize {
                        mark_value(*array.data.add(index), gray);
                    }
                }
            }
            ObjType::Table => {
                let table = &*header.cast::<ObjTable>();
                if !table.metatable.is_null() {
                    mark_header(table.metatable.cast::<GcHeader>(), gray);
                }
                let weak_k = table.flags & TABLE_FLAG_WEAK_K != 0;
                let weak_v = table.flags & TABLE_FLAG_WEAK_V != 0;
                if weak_k || weak_v {
                    weak_tables.push(table as *const ObjTable as *mut ObjTable);
                }
                if !table.entries.is_null() {
                    let capacity = table.mask as usize + 1;
                    for slot in 0..capacity {
                        let entry = &*table.entries.add(slot);
                        if !entry.key.is_nil() {
                            if !weak_k {
                                mark_value(entry.key, gray);
                            }
                            if !weak_v {
                                mark_value(entry.value, gray);
                            }
                        }
                    }
                }
            }
            ObjType::Tuple => {
                let tuple = &*header.cast::<ObjTuple>();
                for value in tuple.values() {
                    mark_value(*value, gray);
                }
            }
            ObjType::Struct => {
                let instance = &*header.cast::<ObjStruct>();
                if !instance.ty.is_null() {
                    mark_header(instance.ty.cast::<GcHeader>(), gray);
                }
                for value in instance.fields() {
                    mark_value(*value, gray);
                }
            }
            ObjType::Enum => {
                let instance = &*header.cast::<ObjEnum>();
                if !instance.ty.is_null() {
                    mark_header(instance.ty.cast::<GcHeader>(), gray);
                }
                for value in instance.fields() {
                    mark_value(*value, gray);
                }
            }
            ObjType::StructType => {
                let descriptor = &*header.cast::<ObjStructType>();
                if !descriptor.name.is_null() {
                    mark_header(descriptor.name.cast::<GcHeader>(), gray);
                }
                if !descriptor.methods.is_null() {
                    mark_header(descriptor.methods.cast::<GcHeader>(), gray);
                }
                if !descriptor.fields.is_null() {
                    for index in 0..descriptor.field_count as usize {
                        let field = &*descriptor.fields.add(index);
                        if !field.name.is_null() {
                            mark_header(field.name.cast::<GcHeader>(), gray);
                        }
                        mark_compact_type_info(field.ty, gray);
                    }
                }
            }
            ObjType::EnumType => {
                let descriptor = &*header.cast::<ObjEnumType>();
                if !descriptor.name.is_null() {
                    mark_header(descriptor.name.cast::<GcHeader>(), gray);
                }
                if !descriptor.methods.is_null() {
                    mark_header(descriptor.methods.cast::<GcHeader>(), gray);
                }
                if !descriptor.variants.is_null() {
                    for index in 0..descriptor.variant_count as usize {
                        let variant = &*descriptor.variants.add(index);
                        if !variant.name.is_null() {
                            mark_header(variant.name.cast::<GcHeader>(), gray);
                        }
                        if !variant.fields.is_null() {
                            for field_index in 0..variant.field_count as usize {
                                let field = &*variant.fields.add(field_index);
                                if !field.name.is_null() {
                                    mark_header(field.name.cast::<GcHeader>(), gray);
                                }
                                mark_compact_type_info(field.ty, gray);
                            }
                        }
                    }
                }
            }
            ObjType::Fiber => {
                let fiber = &*header.cast::<ObjFiber>();
                if !fiber.stack.is_null() {
                    let top = fiber
                        .stack_top
                        .max(fiber.open_top)
                        .min(fiber.stack_capacity) as usize;
                    for index in 0..top {
                        mark_value(*fiber.stack.add(index), gray);
                    }
                }
                if !fiber.frames.is_null() {
                    let frame_count = fiber.frame_count.min(fiber.frame_capacity) as usize;
                    for index in 0..frame_count {
                        let frame = &*fiber.frames.add(index);
                        if !frame.closure.is_null() {
                            mark_header(frame.closure.cast::<GcHeader>(), gray);
                        }
                    }
                }
                let mut open = fiber.open_upvalues;
                while !open.is_null() {
                    mark_header(open.cast::<GcHeader>(), gray);
                    open = (*open).next_open;
                }
                if !fiber.caller.is_null() {
                    mark_header(fiber.caller.cast::<GcHeader>(), gray);
                }
                mark_value(fiber.resume_value, gray);
            }
            ObjType::Upvalue => {
                let upvalue = &*header.cast::<ObjUpvalue>();
                if upvalue.stack_idx == ObjUpvalue::CLOSED_STACK_IDX {
                    mark_value(upvalue.closed, gray);
                } else if !upvalue.location.is_null() {
                    mark_value(*upvalue.location, gray);
                }
            }
            ObjType::Closure => {
                let closure = &*header.cast::<ObjClosure>();
                if !closure.proto.is_null() {
                    mark_header(closure.proto.cast::<GcHeader>(), gray);
                }
                if !closure.upvalues.is_null() {
                    for index in 0..closure.upvalue_count as usize {
                        let cell = *closure.upvalues.add(index);
                        if !cell.is_null() {
                            mark_header(cell.cast::<GcHeader>(), gray);
                        }
                    }
                }
            }
            ObjType::Proto => {
                let proto = &*header.cast::<ObjProto>();
                if !proto.constants.is_null() {
                    for index in 0..proto.const_count as usize {
                        mark_value(*proto.constants.add(index), gray);
                    }
                }
                if !proto.protos.is_null() {
                    for index in 0..proto.proto_count as usize {
                        let child = *proto.protos.add(index);
                        if !child.is_null() {
                            mark_header(child.cast::<GcHeader>(), gray);
                        }
                    }
                }
                if !proto.source_name.is_null() {
                    mark_header(proto.source_name.cast::<GcHeader>(), gray);
                }
                if !proto.name.is_null() {
                    mark_header(proto.name.cast::<GcHeader>(), gray);
                }
            }
            ObjType::NativeFn => {
                let function = &*header.cast::<ObjNativeFn>();
                if !function.name.is_null() {
                    mark_header(function.name.cast::<GcHeader>(), gray);
                }
            }
            ObjType::TypeInfo => {
                let info = &*header.cast::<ObjTypeInfo>();
                if !info.struct_type.is_null() {
                    mark_header(info.struct_type.cast::<GcHeader>(), gray);
                }
                if !info.enum_type.is_null() {
                    mark_header(info.enum_type.cast::<GcHeader>(), gray);
                }
                if !info.tuple_elements.is_null() {
                    for index in 0..info.tuple_arity as usize {
                        let child = *info.tuple_elements.add(index);
                        if !child.is_null() {
                            mark_header(child.cast::<GcHeader>(), gray);
                        }
                    }
                }
            }
            ObjType::Userdata => {
                let userdata = &*header.cast::<ObjUserdata>();
                if let Some(trace) = userdata.descriptor.trace {
                    with_trace_context(gray, || trace(userdata.payload));
                }
            }
            ObjType::String | ObjType::BoxedI64 => {}
        }
    }
}
