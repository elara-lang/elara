use core::mem::size_of;

use elara::ast::Span;
use elara::compiler::{ConstValue, ObjProto, ProtoBuilder, ProtoContext};
use elara::gc::GcAllocator;
use elara::types::ObjTypeInfo;
use elara::value::{
    GcHeader, InternPool, MapEntry, ObjArray, ObjBoxedI64, ObjEnum, ObjString, ObjStruct, ObjTable,
    ObjTuple, ObjType, Value,
};
use elara::vm::{CallFrame, ObjClosure, ObjFiber, ObjNativeFn, ObjUpvalue};

pub fn span() -> Span {
    Span {
        start: 0,
        end: 0,
        line: 1,
        column: 1,
    }
}

pub fn intern(context: &mut ProtoContext<'_>, bytes: &[u8]) -> Value {
    let (alloc, all_objects, pool, gc_color) = (
        &mut *context.alloc,
        &mut *context.all_objects,
        &mut *context.pool,
        context.gc_color,
    );
    let string = pool
        .new_string(alloc, all_objects, gc_color, bytes)
        .expect("interned string");
    Value::from_obj(string.cast::<GcHeader>(), ObjType::String)
}

pub fn build_proto(
    name: &str,
    configure: impl FnOnce(&mut ProtoBuilder, &mut ProtoContext<'_>),
    context: &mut ProtoContext<'_>,
) -> *mut ObjProto {
    let mut builder = ProtoBuilder::new(name);
    configure(&mut builder, context);
    builder.build(context).expect("prototype build")
}

pub fn string_constant(
    builder: &mut ProtoBuilder,
    context: &mut ProtoContext<'_>,
    text: &str,
) -> u16 {
    builder
        .add_constant_value(context, ConstValue::String(text.to_string()), span())
        .expect("string constant")
}

pub fn cleanup_vm_objects(
    alloc: &mut GcAllocator,
    all_objects: *mut GcHeader,
    pool: &mut InternPool,
) {
    // SAFETY: Every node on `all_objects` was allocated by the test's protos,
    // VM constructors, or interning pool; buffers are freed before headers.
    unsafe {
        let mut current = all_objects;
        while !current.is_null() {
            let next = (*current).next;
            match (*current).obj_type {
                ObjType::String => {
                    let string = current.cast::<ObjString>();
                    alloc.free_bytes(
                        current.cast::<u8>(),
                        ObjString::alloc_size((*string).byte_len as usize),
                    );
                }
                ObjType::Array => {
                    let array = current.cast::<ObjArray>();
                    if !(*array).data.is_null() {
                        alloc.free_bytes(
                            (*array).data.cast::<u8>(),
                            (*array).capacity as usize * size_of::<Value>(),
                        );
                    }
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjArray>());
                }
                ObjType::Table => {
                    let table = current.cast::<ObjTable>();
                    if !(*table).entries.is_null() {
                        alloc.free_bytes(
                            (*table).entries.cast::<u8>(),
                            ((*table).mask as usize + 1) * size_of::<MapEntry>(),
                        );
                    }
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjTable>());
                }
                ObjType::Tuple => {
                    let tuple = current.cast::<ObjTuple>();
                    alloc.free_bytes(
                        current.cast::<u8>(),
                        ObjTuple::alloc_size((*tuple).len as usize),
                    );
                }
                ObjType::BoxedI64 => {
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjBoxedI64>());
                }
                ObjType::Proto => {
                    let proto = current.cast::<ObjProto>();
                    if !(*proto).code.is_null() {
                        alloc.free_bytes(
                            (*proto).code.cast::<u8>(),
                            (*proto).code_capacity as usize
                                * size_of::<elara::compiler::Instruction>(),
                        );
                    }
                    if !(*proto).ic_slots.is_null() {
                        alloc.free_bytes(
                            (*proto).ic_slots.cast::<u8>(),
                            (*proto).code_capacity as usize * size_of::<u32>(),
                        );
                    }
                    if !(*proto).constants.is_null() {
                        alloc.free_bytes(
                            (*proto).constants.cast::<u8>(),
                            (*proto).const_capacity as usize * size_of::<Value>(),
                        );
                    }
                    if !(*proto).protos.is_null() {
                        alloc.free_bytes(
                            (*proto).protos.cast::<u8>(),
                            (*proto).proto_capacity as usize * size_of::<*mut ObjProto>(),
                        );
                    }
                    if !(*proto).upvalues.is_null() {
                        alloc.free_bytes(
                            (*proto).upvalues.cast::<u8>(),
                            (*proto).upvalue_count as usize
                                * size_of::<elara::compiler::UpvalDesc>(),
                        );
                    }
                    if !(*proto).line_runs.is_null() {
                        alloc.free_bytes(
                            (*proto).line_runs.cast::<u8>(),
                            (*proto).line_run_capacity as usize
                                * size_of::<elara::compiler::LineRun>(),
                        );
                    }
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjProto>());
                }
                ObjType::Closure => {
                    let closure = current.cast::<ObjClosure>();
                    if !(*closure).upvalues.is_null() {
                        alloc.free_bytes(
                            (*closure).upvalues.cast::<u8>(),
                            (*closure).upvalue_count as usize * size_of::<*mut ObjUpvalue>(),
                        );
                    }
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjClosure>());
                }
                ObjType::NativeFn => {
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjNativeFn>());
                }
                ObjType::Upvalue => {
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjUpvalue>());
                }
                ObjType::Struct => {
                    let instance = current.cast::<ObjStruct>();
                    let field_count = if (*instance).ty.is_null() {
                        0
                    } else {
                        (*(*instance).ty).field_count as usize
                    };
                    alloc.free_bytes(current.cast::<u8>(), ObjStruct::alloc_size(field_count));
                }
                ObjType::Enum => {
                    let instance = current.cast::<ObjEnum>();
                    let field_count = if (*instance).ty.is_null() {
                        0
                    } else {
                        (*(*instance).ty).variant_field_count((*instance).variant)
                    };
                    alloc.free_bytes(current.cast::<u8>(), ObjEnum::alloc_size(field_count));
                }
                ObjType::TypeInfo => {
                    let info = current.cast::<ObjTypeInfo>();
                    if !(*info).tuple_elements.is_null() {
                        alloc.free_bytes(
                            (*info).tuple_elements.cast::<u8>(),
                            (*info).tuple_arity as usize * size_of::<*mut ObjTypeInfo>(),
                        );
                    }
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjTypeInfo>());
                }
                ObjType::Fiber => {
                    let fiber = current.cast::<ObjFiber>();
                    if !(*fiber).stack.is_null() {
                        alloc.free_bytes(
                            (*fiber).stack.cast::<u8>(),
                            (*fiber).stack_capacity as usize * size_of::<Value>(),
                        );
                    }
                    if !(*fiber).frames.is_null() {
                        alloc.free_bytes(
                            (*fiber).frames.cast::<u8>(),
                            (*fiber).frame_capacity as usize * size_of::<CallFrame>(),
                        );
                    }
                    alloc.free_bytes(current.cast::<u8>(), size_of::<ObjFiber>());
                }
                _ => {}
            }
            current = next;
        }
    }
    pool.clear_buckets(alloc);
    assert_eq!(alloc.bytes_allocated, 0);
}
