mod common;

use core::cell::RefCell;
use core::ptr::{NonNull, null_mut};
use std::rc::Rc;

use common::parse_ok;
use elara::compiler::{CallError, ResolvedMethod, compile_module, dispatch_call, resolve_method};
use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{
    GcHeader, InternPool, MapEntry, ObjEnum, ObjEnumType, ObjString, ObjStruct, ObjStructType,
    ObjTable, ObjType, Value,
};

fn compile_source(
    source: &str,
) -> Result<elara::compiler::CompiledModule, elara::compiler::CompileError> {
    let module = parse_ok(source);
    compile_module(&module)
}

#[test]
fn methods_bind_self_resolve_on_struct_enum_and_table_and_report_missing_methods() {
    let compiled = compile_source(
        "fn Vec:norm() -> int { return self.x }\n\
type Vec = struct { x: int }\n\
type Shape = enum { Circle, None }\n\
fn Shape:area() -> int { return 1 }\n",
    )
    .expect("methods compile");
    assert!(compiled.binding("norm").is_none());
    assert!(compiled.binding("area").is_none());
    let norm_fn = compiled.function("norm").expect("norm function");
    assert_eq!(norm_fn.method_type.as_deref(), Some("Vec"));
    let area_fn = compiled.function("area").expect("area function");
    assert_eq!(area_fn.method_type.as_deref(), Some("Shape"));

    let error = compile_source("fn Missing:run() {}\n").expect_err("unknown method type");
    assert_eq!(error.status, ElaraStatus::ErrType);
    assert_eq!(error.message, "Unknown type 'Missing'");
    let error = compile_source("fn int:run() {}\n").expect_err("builtin method type");
    assert_eq!(error.status, ElaraStatus::ErrType);
    assert_eq!(error.message, "int is not a struct or enum");
    let error = compile_source("type Id = int\nfn Id:run() {}\n").expect_err("alias method type");
    assert_eq!(error.status, ElaraStatus::ErrType);
    assert_eq!(error.message, "Id is not a struct or enum");
    let error =
        compile_source("type Vec = struct { x: int }\nfn Vec:norm() {}\nfn Vec:norm() {}\n")
            .expect_err("duplicate method");
    assert_eq!(error.status, ElaraStatus::ErrType);
    assert_eq!(error.message, "Duplicate method 'norm' on type 'Vec'");

    let error = compile_source("fn bad() -> any { return self }\n").expect_err("self outside");
    assert_eq!(error.status, ElaraStatus::ErrSyntax);
    assert_eq!(error.message, "self is only valid inside a method");
    let error = compile_source("type Vec = struct { x: int }\nfn Vec:bad() { self = 1 }\n")
        .expect_err("assign self");
    assert_eq!(error.status, ElaraStatus::ErrSyntax);
    assert_eq!(error.message, "Cannot assign to 'self'");

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);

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

    let point_name = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"Point")
        .expect("Point");
    let norm_key = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"norm")
        .expect("norm");
    let norm_key_value = Value::from_obj(norm_key.cast::<GcHeader>(), ObjType::String);
    let mut struct_method_entries = [MapEntry {
        key: norm_key_value,
        value: closure_value,
        hash: 0,
        psl: 0,
        flags: 0,
    }];
    let mut struct_methods = ObjTable {
        header: GcHeader::new(ObjType::Table, 0),
        entries: struct_method_entries.as_mut_ptr(),
        metatable: null_mut(),
        gclist: null_mut(),
        count: 1,
        mask: 0,
        version: 0,
        flags: 0,
        reserved: [0; 8],
    };
    let mut point_type = ObjStructType {
        header: GcHeader::new(ObjType::StructType, 0),
        name: point_name.as_ptr(),
        fields: null_mut(),
        methods: &raw mut struct_methods,
        field_count: 0,
        reserved: [0; 6],
    };
    let mut point_instance = ObjStruct {
        header: GcHeader::new(ObjType::Struct, 0),
        ty: &raw mut point_type,
    };
    let point_value = Value::from_obj(
        NonNull::new(&raw mut point_instance.header).expect("non-null"),
        ObjType::Struct,
    );
    let resolved = resolve_method(point_value, "norm").expect("struct method");
    let ResolvedMethod::Callable { callable, receiver } = resolved else {
        panic!("expected callable struct method");
    };
    assert_eq!(callable, closure_value);
    assert_eq!(receiver, point_value);
    let error = resolve_method(point_value, "missing").expect_err("missing struct method");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "Unknown method 'missing' on type 'Point'");

    let invocations = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&invocations);
    let mut invoke = move |callee: Value, args: &[Value]| -> Result<Value, CallError> {
        log.borrow_mut().push((callee, args.to_vec()));
        Ok(Value::from_i48(1))
    };
    let mut forwarded = vec![receiver];
    forwarded.push(Value::from_i48(2));
    dispatch_call(callable, &forwarded, &mut invoke).expect("method call");
    let recorded = invocations.borrow();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].0, closure_value);
    assert_eq!(recorded[0].1, vec![point_value, Value::from_i48(2)]);
    drop(recorded);

    let shape_name = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"Shape")
        .expect("Shape");
    let area_key = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"area")
        .expect("area");
    let area_key_value = Value::from_obj(area_key.cast::<GcHeader>(), ObjType::String);
    let mut enum_method_entries = [MapEntry {
        key: area_key_value,
        value: native_value,
        hash: 0,
        psl: 0,
        flags: 0,
    }];
    let mut enum_methods = ObjTable {
        header: GcHeader::new(ObjType::Table, 0),
        entries: enum_method_entries.as_mut_ptr(),
        metatable: null_mut(),
        gclist: null_mut(),
        count: 1,
        mask: 0,
        version: 0,
        flags: 0,
        reserved: [0; 8],
    };
    let mut shape_type = ObjEnumType {
        header: GcHeader::new(ObjType::EnumType, 0),
        name: shape_name.as_ptr(),
        variants: null_mut(),
        methods: &raw mut enum_methods,
        variant_count: 0,
        reserved: [0; 6],
    };
    let mut shape_instance = ObjEnum {
        header: GcHeader::new(ObjType::Enum, 0),
        ty: &raw mut shape_type,
        variant: 0,
        reserved: 0,
    };
    let shape_value = Value::from_obj(
        NonNull::new(&raw mut shape_instance.header).expect("non-null"),
        ObjType::Enum,
    );
    let resolved = resolve_method(shape_value, "area").expect("enum method");
    let ResolvedMethod::Callable { callable, receiver } = resolved else {
        panic!("expected callable enum method");
    };
    assert_eq!(callable, native_value);
    assert_eq!(receiver, shape_value);
    let error = resolve_method(shape_value, "missing").expect_err("missing enum method");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "Unknown method 'missing' on type 'Shape'");

    let greet_key = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"greet")
        .expect("greet");
    let greet_key_value = Value::from_obj(greet_key.cast::<GcHeader>(), ObjType::String);
    let age_key = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"age")
        .expect("age");
    let age_key_value = Value::from_obj(age_key.cast::<GcHeader>(), ObjType::String);
    let mut table_entries = [
        MapEntry {
            key: greet_key_value,
            value: native_value,
            hash: 0,
            psl: 0,
            flags: 0,
        },
        MapEntry {
            key: age_key_value,
            value: Value::from_i48(3),
            hash: 0,
            psl: 0,
            flags: 0,
        },
    ];
    let mut table = ObjTable {
        header: GcHeader::new(ObjType::Table, 0),
        entries: table_entries.as_mut_ptr(),
        metatable: null_mut(),
        gclist: null_mut(),
        count: 2,
        mask: 1,
        version: 0,
        flags: 0,
        reserved: [0; 8],
    };
    let table_value = Value::from_obj(
        NonNull::new(&raw mut table.header).expect("non-null"),
        ObjType::Table,
    );
    let resolved = resolve_method(table_value, "greet").expect("table method");
    let ResolvedMethod::Callable { callable, receiver } = resolved else {
        panic!("expected callable table method");
    };
    assert_eq!(callable, native_value);
    assert_eq!(receiver, table_value);
    let error = resolve_method(table_value, "age").expect_err("non-callable table method");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "Attempt to call a non-function value (int)");
    let error = resolve_method(table_value, "missing").expect_err("missing table method");
    assert_eq!(error.message, "Attempt to call a non-function value (nil)");

    let mut array_header = GcHeader::new(ObjType::Array, 0);
    let array_value = Value::from_obj(
        NonNull::new(&raw mut array_header).expect("non-null"),
        ObjType::Array,
    );
    assert_eq!(
        resolve_method(array_value, "push").expect("array push"),
        ResolvedMethod::ArrayIntrinsic {
            name: "push".to_string()
        }
    );
    assert_eq!(
        resolve_method(array_value, "sort").expect("array sort"),
        ResolvedMethod::ArrayIntrinsic {
            name: "sort".to_string()
        }
    );
    let error = resolve_method(array_value, "missing").expect_err("unknown array method");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "Attempt to call method 'missing' on array");
    let error = resolve_method(Value::from_i48(1), "run").expect_err("method on int");
    assert_eq!(error.message, "Attempt to call method 'run' on int");

    // SAFETY: Every string object on `all_objects` was allocated through
    // `alloc` by the interning pool.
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
