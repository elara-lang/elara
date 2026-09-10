use core::ptr::{NonNull, null_mut};

use elara::compiler::{IterableItem, IterableIterator, IterableValue};
use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{GcHeader, InternPool, MapEntry, ObjArray, ObjString, ObjTable, ObjType, Value};

pub fn iterable_iterators_cover_arrays_tables_strings_and_mutation_errors() {
    let mut array_data = [Value::from_i48(10), Value::from_i48(20)];
    let mut array = ObjArray {
        header: GcHeader::new(ObjType::Array, 0),
        data: array_data.as_mut_ptr(),
        len: 2,
        capacity: 2,
        version: 7,
        reserved: 0,
    };
    let array_value = Value::from_obj(
        NonNull::new(&raw mut array.header).expect("non-null"),
        ObjType::Array,
    );
    assert_eq!(
        IterableIterator::new(array_value, false)
            .expect("array iterator")
            .collect_items()
            .expect("array items"),
        vec![
            IterableItem {
                key: None,
                value: IterableValue::Value(Value::from_i48(10)),
            },
            IterableItem {
                key: None,
                value: IterableValue::Value(Value::from_i48(20)),
            },
        ]
    );
    assert_eq!(
        IterableIterator::new(array_value, true)
            .expect("array key/value iterator")
            .collect_items()
            .expect("array key/value items"),
        vec![
            IterableItem {
                key: Some(IterableValue::Int(0)),
                value: IterableValue::Value(Value::from_i48(10)),
            },
            IterableItem {
                key: Some(IterableValue::Int(1)),
                value: IterableValue::Value(Value::from_i48(20)),
            },
        ]
    );
    let mut array_iterator = IterableIterator::new(array_value, false).expect("array iterator");
    assert!(array_iterator.next_item().expect("first item").is_some());
    array.version += 1;
    let error = array_iterator
        .next_item()
        .expect_err("array mutation must be detected");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "Array modified during iteration");
    assert_eq!(array.version, 8);

    let mut table_entries = [
        MapEntry {
            key: Value::from_i48(1),
            value: Value::from_i48(10),
            hash: 0,
            psl: 0,
            flags: 0,
        },
        MapEntry::EMPTY,
        MapEntry {
            key: Value::from_i48(2),
            value: Value::from_i48(20),
            hash: 0,
            psl: 0,
            flags: 0,
        },
        MapEntry::EMPTY,
    ];
    let mut table = ObjTable {
        header: GcHeader::new(ObjType::Table, 0),
        entries: table_entries.as_mut_ptr(),
        metatable: null_mut(),
        gclist: null_mut(),
        count: 2,
        mask: 3,
        version: 5,
        flags: 0,
        reserved: [0; 8],
    };
    let table_value = Value::from_obj(
        NonNull::new(&raw mut table.header).expect("non-null"),
        ObjType::Table,
    );
    assert_eq!(
        IterableIterator::new(table_value, false)
            .expect("table iterator")
            .collect_items()
            .expect("table items"),
        vec![
            IterableItem {
                key: None,
                value: IterableValue::Value(Value::from_i48(10)),
            },
            IterableItem {
                key: None,
                value: IterableValue::Value(Value::from_i48(20)),
            },
        ]
    );
    assert_eq!(
        IterableIterator::new(table_value, true)
            .expect("table key/value iterator")
            .collect_items()
            .expect("table key/value items"),
        vec![
            IterableItem {
                key: Some(IterableValue::Value(Value::from_i48(1))),
                value: IterableValue::Value(Value::from_i48(10)),
            },
            IterableItem {
                key: Some(IterableValue::Value(Value::from_i48(2))),
                value: IterableValue::Value(Value::from_i48(20)),
            },
        ]
    );
    let mut table_iterator = IterableIterator::new(table_value, false).expect("table iterator");
    assert!(table_iterator.next_item().expect("first item").is_some());
    table.version += 1;
    let error = table_iterator
        .next_item()
        .expect_err("table mutation must be detected");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "Table modified during iteration");
    assert_eq!(table.version, 6);

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let string_object = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"abc")
        .expect("string allocation");
    let string_value = Value::from_obj(string_object.cast::<GcHeader>(), ObjType::String);
    assert_eq!(
        IterableIterator::new(string_value, false)
            .expect("string iterator")
            .collect_items()
            .expect("string items"),
        vec![
            IterableItem {
                key: None,
                value: IterableValue::Byte(b'a'),
            },
            IterableItem {
                key: None,
                value: IterableValue::Byte(b'b'),
            },
            IterableItem {
                key: None,
                value: IterableValue::Byte(b'c'),
            },
        ]
    );
    assert_eq!(
        IterableIterator::new(string_value, true)
            .expect("indexed string iterator")
            .collect_items()
            .expect("indexed string items"),
        vec![
            IterableItem {
                key: Some(IterableValue::Int(0)),
                value: IterableValue::Byte(b'a'),
            },
            IterableItem {
                key: Some(IterableValue::Int(1)),
                value: IterableValue::Byte(b'b'),
            },
            IterableItem {
                key: Some(IterableValue::Int(2)),
                value: IterableValue::Byte(b'c'),
            },
        ]
    );

    for (value, expected_type) in [
        (Value::from_i48(1), "int"),
        (Value::NIL, "nil"),
        (Value::TRUE, "bool"),
    ] {
        let error = IterableIterator::new(value, false).expect_err("non-iterable");
        assert_eq!(error.status, ElaraStatus::ErrRuntime);
        assert_eq!(
            error.message,
            format!("Cannot iterate over {expected_type}")
        );
    }

    // SAFETY: The string object on `all_objects` was allocated through `alloc`
    // by the interning pool.
    unsafe {
        let mut current = all_objects;
        while !current.is_null() {
            let next = (*current).next;
            if (*current).obj_type == ObjType::String {
                let string = current.cast::<ObjString>();
                let bytes = ObjString::alloc_size((*string).byte_len as usize);
                alloc.free_bytes(current.cast::<u8>(), bytes);
            }
            current = next;
        }
    }
    pool.clear_buckets(&mut alloc);
    assert_eq!(alloc.bytes_allocated, 0);
}
