use core::ptr::{NonNull, null_mut};

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{
    GcHeader, InternPool, ObjArray, ObjBoxedI64, ObjEnum, ObjEnumType, ObjStruct, ObjStructType,
    ObjTable, ObjTuple, ObjType, Value, table_from_entries, table_set_metatable,
};
use elara::vm::{ObjFiber, PreludeContext, PreludeRuntime, RaisedError};

use super::support::{cleanup_objects, intern_value, string_bytes};

pub fn tostring_formats_all_types_and_uses_tostring_metamethods() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);

    let string_value = intern_value(&mut pool, &mut alloc, &mut all_objects, b"hello");
    let method_key = intern_value(&mut pool, &mut alloc, &mut all_objects, b"__tostring");
    let custom_result = intern_value(&mut pool, &mut alloc, &mut all_objects, b"custom-table");
    let struct_result = intern_value(&mut pool, &mut alloc, &mut all_objects, b"point!");
    let point_name = intern_value(&mut pool, &mut alloc, &mut all_objects, b"Point");
    let shape_name = intern_value(&mut pool, &mut alloc, &mut all_objects, b"Shape");

    let mut table_fn_header = GcHeader::new(ObjType::Closure, 0);
    let table_fn = Value::from_obj(
        NonNull::new(&raw mut table_fn_header).expect("non-null"),
        ObjType::Closure,
    );
    let mut struct_fn_header = GcHeader::new(ObjType::NativeFn, 0);
    let struct_fn = Value::from_obj(
        NonNull::new(&raw mut struct_fn_header).expect("non-null"),
        ObjType::NativeFn,
    );
    let mut bad_fn_header = GcHeader::new(ObjType::Closure, 0);
    let bad_fn = Value::from_obj(
        NonNull::new(&raw mut bad_fn_header).expect("non-null"),
        ObjType::Closure,
    );

    let meta = table_from_entries(&[(method_key, table_fn)], &mut alloc, &mut all_objects, 0)
        .expect("table metatable");
    let target = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("table target");
    table_set_metatable(target, meta).expect("set table metatable");
    let bad_meta = table_from_entries(&[(method_key, bad_fn)], &mut alloc, &mut all_objects, 0)
        .expect("bad metatable");
    let bad_target = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("bad target");
    table_set_metatable(bad_target, bad_meta).expect("set bad metatable");

    let point_methods =
        table_from_entries(&[(method_key, struct_fn)], &mut alloc, &mut all_objects, 0)
            .expect("struct methods");
    let methods_ptr = point_methods.as_obj().cast::<ObjTable>();
    let mut struct_type = ObjStructType {
        header: GcHeader::new(ObjType::StructType, 0),
        name: point_name.as_obj().cast::<elara::value::ObjString>(),
        fields: null_mut(),
        methods: methods_ptr,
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
    let mut plain_struct_type = ObjStructType {
        header: GcHeader::new(ObjType::StructType, 0),
        name: point_name.as_obj().cast::<elara::value::ObjString>(),
        fields: null_mut(),
        methods: null_mut(),
        field_count: 0,
        reserved: [0; 6],
    };
    let mut plain_struct_instance = ObjStruct {
        header: GcHeader::new(ObjType::Struct, 0),
        ty: &raw mut plain_struct_type,
    };
    let plain_struct_value = Value::from_obj(
        NonNull::new(&raw mut plain_struct_instance.header).expect("non-null"),
        ObjType::Struct,
    );
    let mut enum_type = ObjEnumType {
        header: GcHeader::new(ObjType::EnumType, 0),
        name: shape_name.as_obj().cast::<elara::value::ObjString>(),
        variants: null_mut(),
        methods: null_mut(),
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

    let array = ObjArray::from_values(&mut alloc, &mut all_objects, 0, &[Value::from_i48(1)])
        .expect("array");
    let array_value = Value::from_obj(array.cast::<GcHeader>(), ObjType::Array);
    let plain_table =
        table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("plain table");
    let tuple = ObjTuple::from_values(
        &mut alloc,
        &mut all_objects,
        0,
        &[Value::from_i48(1), Value::TRUE],
    )
    .expect("tuple");
    let tuple_value = Value::from_obj(tuple.cast::<GcHeader>(), ObjType::Tuple);
    let fiber = ObjFiber::new(&mut alloc, &mut all_objects, 0).expect("fiber");
    let fiber_value = Value::from_obj(fiber.cast::<GcHeader>(), ObjType::Fiber);
    let mut userdata_header = GcHeader::new(ObjType::Userdata, 0);
    let userdata_value = Value::from_obj(
        NonNull::new(&raw mut userdata_header).expect("non-null"),
        ObjType::Userdata,
    );
    let mut boxed = ObjBoxedI64::new(i64::MAX, 0);
    let boxed_value = Value::from_obj(
        NonNull::new(&raw mut boxed.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    let mut function_header = GcHeader::new(ObjType::Closure, 0);
    let function_value = Value::from_obj(
        NonNull::new(&raw mut function_header).expect("non-null"),
        ObjType::Closure,
    );

    let cases = [
        (Value::NIL, "nil"),
        (Value::TRUE, "true"),
        (Value::FALSE, "false"),
        (Value::from_i48(-42), "-42"),
        (boxed_value, "9223372036854775807"),
        (Value::from_f64(2.5), "2.5"),
        (Value::from_f64(2.0), "2"),
        (Value::from_f64(f64::NAN), "nan"),
        (Value::from_f64(f64::INFINITY), "inf"),
        (Value::from_f64(f64::NEG_INFINITY), "-inf"),
        (Value::from_f64(-0.0), "-0"),
        (string_value, "hello"),
        (tuple_value, "<tuple>"),
        (array_value, "<array>"),
        (plain_table, "<table>"),
        (function_value, "<function>"),
        (fiber_value, "<fiber>"),
        (userdata_value, "<userdata>"),
        (plain_struct_value, "<struct Point>"),
        (enum_value, "<enum Shape>"),
    ];

    let mut context = PreludeContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let runtime = PreludeRuntime::new();
    let mut invoke = |callee: Value, args: &[Value]| -> Result<Value, RaisedError> {
        if callee == table_fn {
            assert_eq!(args, &[target]);
            return Ok(custom_result);
        }
        if callee == struct_fn {
            assert_eq!(args, &[struct_value]);
            return Ok(struct_result);
        }
        if callee == bad_fn {
            assert_eq!(args, &[bad_target]);
            return Ok(Value::from_i48(1));
        }
        panic!("unexpected metamethod invocation");
    };

    for (value, expected) in cases {
        let rendered = runtime
            .tostring(&mut context, &[value], &mut invoke)
            .expect("tostring value");
        assert_eq!(
            string_bytes(rendered),
            expected.as_bytes(),
            "value={value:?}"
        );
    }
    let table_rendered = runtime
        .tostring(&mut context, &[target], &mut invoke)
        .expect("table __tostring");
    assert_eq!(string_bytes(table_rendered), b"custom-table");
    let struct_rendered = runtime
        .tostring(&mut context, &[struct_value], &mut invoke)
        .expect("struct __tostring");
    assert_eq!(string_bytes(struct_rendered), b"point!");
    let error = runtime
        .tostring(&mut context, &[bad_target], &mut invoke)
        .expect_err("non-string __tostring");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "__tostring must return a string");
    for args in [vec![], vec![Value::NIL, Value::NIL]] {
        let error = runtime
            .tostring(&mut context, &args, &mut invoke)
            .expect_err("tostring arity");
        assert_eq!(error.status, ElaraStatus::ErrRuntime);
        assert_eq!(error.message, "tostring expects 1 argument");
    }
    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
