use core::mem::size_of;
use core::ptr::{NonNull, null_mut};
use std::cell::RefCell;
use std::rc::Rc;

use elara::compiler::DeferStack;
use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{
    GcHeader, InternPool, MapEntry, MetamethodError, ObjEnum, ObjEnumType, ObjString, ObjStruct,
    ObjStructType, ObjTable, ObjType, Value, table_from_entries, table_set_metatable,
};

fn intern_value(
    pool: &mut InternPool,
    alloc: &mut GcAllocator,
    all_objects: &mut *mut GcHeader,
    bytes: &[u8],
) -> Value {
    let string = pool
        .new_string(alloc, all_objects, 0, bytes)
        .expect("interned string");
    Value::from_obj(string.cast::<GcHeader>(), ObjType::String)
}

fn function_value(header: &mut GcHeader) -> Value {
    Value::from_obj(
        NonNull::new(&raw mut *header).expect("non-null"),
        ObjType::Closure,
    )
}

pub fn defer_without_close_metamethod_raises_exact_error_and_nil_false_are_ignored() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let key_close = intern_value(&mut pool, &mut alloc, &mut all_objects, b"__close");
    let mut close_header = GcHeader::new(ObjType::Closure, 0);
    let close_fn = function_value(&mut close_header);
    let mut block_header = GcHeader::new(ObjType::Closure, 0);
    let block_fn = function_value(&mut block_header);

    let calls = Rc::new(RefCell::new(Vec::new()));
    let mut invoke = {
        let calls = Rc::clone(&calls);
        move |callee: Value, args: &[Value]| -> Result<Value, MetamethodError> {
            calls.borrow_mut().push((callee, args.to_vec()));
            Ok(Value::NIL)
        }
    };

    let meta_close = table_from_entries(&[(key_close, close_fn)], &mut alloc, &mut all_objects, 0)
        .expect("close metatable");
    let table = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("close table");
    table_set_metatable(table, meta_close).expect("set close metatable");

    let struct_methods =
        table_from_entries(&[(key_close, close_fn)], &mut alloc, &mut all_objects, 0)
            .expect("struct close methods");
    let mut struct_type = ObjStructType {
        header: GcHeader::new(ObjType::StructType, 0),
        name: null_mut(),
        fields: null_mut(),
        methods: struct_methods.as_obj().cast::<ObjTable>(),
        field_count: 0,
        reserved: [0; 6],
    };
    let mut struct_instance = ObjStruct {
        header: GcHeader::new(ObjType::Struct, 0),
        ty: &raw mut struct_type,
    };
    let struct_value = Value::from_obj(
        NonNull::new(&raw mut struct_instance.header).expect("non-null"),
        ObjType::Struct,
    );

    let enum_methods =
        table_from_entries(&[(key_close, close_fn)], &mut alloc, &mut all_objects, 0)
            .expect("enum close methods");
    let mut enum_type = ObjEnumType {
        header: GcHeader::new(ObjType::EnumType, 0),
        name: null_mut(),
        variants: null_mut(),
        methods: enum_methods.as_obj().cast::<ObjTable>(),
        variant_count: 0,
        reserved: [0; 6],
    };
    let mut enum_instance = ObjEnum {
        header: GcHeader::new(ObjType::Enum, 0),
        ty: &raw mut enum_type,
        variant: 0,
        reserved: 0,
    };
    let enum_value = Value::from_obj(
        NonNull::new(&raw mut enum_instance.header).expect("non-null"),
        ObjType::Enum,
    );

    let mut ignored = DeferStack::new();
    ignored.push_close(Value::NIL);
    ignored.push_close(Value::FALSE);
    ignored
        .drain(Value::NIL, &mut invoke)
        .expect("nil and false are ignored");
    assert!(ignored.is_empty());
    assert!(calls.borrow().is_empty());

    let mut stack = DeferStack::new();
    stack.push_block(block_fn);
    stack.push_close(table);
    stack.push_close(struct_value);
    stack.push_close(enum_value);
    assert_eq!(stack.len(), 4);
    let err = Value::from_i48(9);
    stack.drain(err, &mut invoke).expect("defer stack drains");
    assert!(stack.is_empty());
    let recorded = calls.borrow();
    assert_eq!(recorded.len(), 4);
    assert_eq!(recorded[0], (close_fn, vec![enum_value, err]));
    assert_eq!(recorded[1], (close_fn, vec![struct_value, err]));
    assert_eq!(recorded[2], (close_fn, vec![table, err]));
    assert_eq!(recorded[3], (block_fn, Vec::new()));
    drop(recorded);

    let mut normal = DeferStack::new();
    normal.push_close(table);
    normal
        .drain(Value::NIL, &mut invoke)
        .expect("normal drain passes nil error");
    let recorded = calls.borrow();
    assert_eq!(
        recorded.last().cloned(),
        Some((close_fn, vec![table, Value::NIL]))
    );
    drop(recorded);

    let plain = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("plain table");
    let mut missing = DeferStack::new();
    missing.push_close(plain);
    let error = missing
        .drain(Value::NIL, &mut invoke)
        .expect_err("missing close metamethod");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(
        error.message,
        "Variable marked with 'defer' has no '__close' metamethod"
    );

    // SAFETY: Every object on `all_objects` was allocated through `alloc` by
    // the table constructors and interning pool above; buffers are freed
    // before their headers.
    unsafe {
        let mut current = all_objects;
        while !current.is_null() {
            let next = (*current).next;
            match (*current).obj_type {
                ObjType::String => {
                    let string = current.cast::<ObjString>();
                    let bytes = ObjString::alloc_size((*string).byte_len as usize);
                    alloc.free_bytes(current.cast::<u8>(), bytes);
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
                _ => {}
            }
            current = next;
        }
    }
    pool.clear_buckets(&mut alloc);
    assert_eq!(alloc.bytes_allocated, 0);
}
