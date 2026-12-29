use core::ffi::c_void;
use core::ptr::{NonNull, null_mut};

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{
    GcHeader, InternPool, ObjArray, ObjBoxedI64, ObjEnum, ObjEnumType, ObjStruct, ObjStructType,
    ObjTuple, ObjType, Value, table_from_entries,
};
use elara::vm::{ObjFiber, PreludeContext, PreludeRuntime};

use super::support::{cleanup_objects, intern_value, string_bytes};

pub fn type_returns_canonical_names_for_all_runtime_types() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);

    let string_value = intern_value(&mut pool, &mut alloc, &mut all_objects, b"hello");
    let array = ObjArray::from_values(&mut alloc, &mut all_objects, 0, &[Value::from_i48(1)])
        .expect("array");
    let array_value = Value::from_obj(array.cast::<GcHeader>(), ObjType::Array);
    let table_value = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("table");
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

    let mut closure_header = GcHeader::new(ObjType::Closure, 0);
    let closure_value = Value::from_obj(
        NonNull::new(&raw mut closure_header).expect("non-null"),
        ObjType::Closure,
    );
    let mut native_header = GcHeader::new(ObjType::NativeFn, 0);
    let native_value = Value::from_obj(
        NonNull::new(&raw mut native_header).expect("non-null"),
        ObjType::NativeFn,
    );
    let mut userdata_header = GcHeader::new(ObjType::Userdata, 0);
    let userdata_value = Value::from_obj(
        NonNull::new(&raw mut userdata_header).expect("non-null"),
        ObjType::Userdata,
    );
    let mut boxed = ObjBoxedI64::new(1_i64 << 50, 0);
    let boxed_value = Value::from_obj(
        NonNull::new(&raw mut boxed.header).expect("non-null"),
        ObjType::BoxedI64,
    );
    let lightud_value = Value::from_lightud(std::ptr::dangling_mut::<c_void>());

    let point_name = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"Point")
        .expect("Point name");
    let shape_name = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"Shape")
        .expect("Shape name");
    let mut struct_type = ObjStructType {
        header: GcHeader::new(ObjType::StructType, 0),
        name: point_name.as_ptr(),
        fields: null_mut(),
        methods: null_mut(),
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
    let mut enum_type = ObjEnumType {
        header: GcHeader::new(ObjType::EnumType, 0),
        name: shape_name.as_ptr(),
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

    let cases = [
        (Value::NIL, "nil"),
        (Value::TRUE, "bool"),
        (Value::FALSE, "bool"),
        (Value::from_i48(42), "int"),
        (boxed_value, "int"),
        (Value::from_f64(1.5), "float"),
        (string_value, "string"),
        (array_value, "array"),
        (table_value, "table"),
        (tuple_value, "tuple"),
        (closure_value, "function"),
        (native_value, "function"),
        (fiber_value, "fiber"),
        (userdata_value, "userdata"),
        (lightud_value, "userdata"),
        (struct_value, "Point"),
        (enum_value, "Shape"),
    ];

    let mut context = PreludeContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let runtime = PreludeRuntime::new();
    for (value, expected) in cases {
        let result = runtime
            .type_of(&mut context, &[value])
            .expect("type of value");
        assert_eq!(string_bytes(result), expected.as_bytes(), "value={value:?}");
    }
    for args in [vec![], vec![Value::NIL, Value::NIL]] {
        let error = runtime
            .type_of(&mut context, &args)
            .expect_err("type arity");
        assert_eq!(error.status, ElaraStatus::ErrRuntime);
        assert_eq!(error.message, "type expects 1 argument");
    }
    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
