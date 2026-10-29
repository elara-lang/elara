use crate::gc::{GC_BLACK, GC_FIXED, GC_GRAY};
use crate::value::{
    GcHeader, ObjArray, ObjEnum, ObjEnumType, ObjStruct, ObjStructType, ObjTable, ObjTuple,
    ObjType, Value,
};
use crate::vm::{ObjClosure, ObjFiber, ObjUpvalue};

pub(super) fn mark_value(value: Value, gray: &mut Vec<*mut GcHeader>) {
    if value.is_obj() {
        mark_header(value.as_obj(), gray);
    }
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

pub(super) fn mark_children(header: *mut GcHeader, gray: &mut Vec<*mut GcHeader>) {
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
                if !table.entries.is_null() {
                    let capacity = table.mask as usize + 1;
                    for slot in 0..capacity {
                        let entry = &*table.entries.add(slot);
                        if !entry.key.is_nil() {
                            mark_value(entry.key, gray);
                            mark_value(entry.value, gray);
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
            ObjType::String
            | ObjType::BoxedI64
            | ObjType::Proto
            | ObjType::NativeFn
            | ObjType::Userdata
            | ObjType::TypeInfo => {}
        }
    }
}
