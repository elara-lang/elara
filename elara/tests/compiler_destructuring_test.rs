mod common;

use core::ptr::{NonNull, null_mut};

use common::parse_ok;
use elara::ast::{BindingKind, Module, Pattern, PatternKind, StmtKind, VarDecl};
use elara::compiler::{bind_destructuring, compile_module};
use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{
    FieldDesc, GcHeader, InternPool, ObjArray, ObjString, ObjStruct, ObjStructType, ObjTuple,
    ObjType, Value,
};

fn pattern_contains(pattern: &Pattern, name: &str) -> bool {
    match &pattern.kind {
        PatternKind::Ident { name: bound, .. } => bound == name,
        PatternKind::Tuple(elements) | PatternKind::Or(elements) => elements
            .iter()
            .any(|element| pattern_contains(element, name)),
        PatternKind::Array { elements, rest } => {
            elements
                .iter()
                .any(|element| pattern_contains(element, name))
                || matches!(rest, Some(Some(bound)) if bound == name)
        }
        PatternKind::Struct { fields, .. } => fields
            .iter()
            .any(|field| pattern_contains(&field.pattern, name)),
        PatternKind::Enum { payload, .. } => match payload {
            elara::ast::EnumPatternPayload::Unit => false,
            elara::ast::EnumPatternPayload::Tuple(elements) => elements
                .iter()
                .any(|element| pattern_contains(element, name)),
            elara::ast::EnumPatternPayload::Struct { fields, .. } => fields
                .iter()
                .any(|field| pattern_contains(&field.pattern, name)),
        },
        PatternKind::Wildcard | PatternKind::Literal(_) => false,
    }
}

fn find_var<'a>(module: &'a Module, name: &str) -> &'a VarDecl {
    for statement in &module.statements {
        if let StmtKind::Var(var) = &statement.kind
            && pattern_contains(&var.pattern, name)
        {
            return var;
        }
    }
    panic!("missing binding {name}");
}

fn assert_pattern_failure(result: Result<Vec<(String, Value)>, elara::compiler::PatternBindError>) {
    let error = result.expect_err("expected pattern failure");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "Pattern match failed");
}

#[test]
fn destructuring_binds_tuples_arrays_and_structs_and_reports_pattern_failures() {
    let module = parse_ok(
        "type Point = struct { x: int, y: int }\n\
var pair = (1, 2)\n\
var numbers = [3, 4]\n\
var origin = Point { x: 5, y: 6 }\n\
let (a, b) = pair\n\
var [first, second] = numbers\n\
let Point { x, y } = origin\n",
    );
    let compiled = compile_module(&module).expect("destructuring compiles");
    let a = compiled.binding("a").expect("a");
    let b = compiled.binding("b").expect("b");
    assert_eq!(a.kind, BindingKind::Let);
    assert!(!a.mutable);
    assert_eq!(a.register, Some(4));
    assert_eq!(b.register, Some(5));
    assert!(!b.mutable);
    let first = compiled.binding("first").expect("first");
    let second = compiled.binding("second").expect("second");
    assert_eq!(first.kind, BindingKind::Var);
    assert!(first.mutable);
    assert_eq!(first.register, Some(6));
    assert_eq!(second.register, Some(7));
    assert!(second.mutable);
    let x = compiled.binding("x").expect("x");
    let y = compiled.binding("y").expect("y");
    assert_eq!(x.kind, BindingKind::Let);
    assert!(!x.mutable);
    assert_eq!(x.register, Some(8));
    assert_eq!(y.register, Some(9));
    assert_eq!(compiled.register_count, 10);

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let point_name = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"Point")
        .expect("Point");
    let x_name = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"x")
        .expect("x");
    let y_name = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"y")
        .expect("y");

    let tuple_pattern = &find_var(&module, "a").pattern;
    let tuple = ObjTuple::from_values(
        &mut alloc,
        &mut all_objects,
        0,
        &[Value::from_i48(1), Value::from_i48(2)],
    )
    .expect("tuple");
    let tuple_value = Value::from_obj(tuple.cast::<GcHeader>(), ObjType::Tuple);
    assert_eq!(
        bind_destructuring(tuple_pattern, tuple_value).expect("tuple binding"),
        vec![
            ("a".to_string(), Value::from_i48(1)),
            ("b".to_string(), Value::from_i48(2)),
        ]
    );
    assert_pattern_failure(bind_destructuring(tuple_pattern, Value::NIL));

    let array_pattern = &find_var(&module, "first").pattern;
    let mut array_data = [Value::from_i48(3), Value::from_i48(4)];
    let mut array = ObjArray {
        header: GcHeader::new(ObjType::Array, 0),
        data: array_data.as_mut_ptr(),
        len: 2,
        capacity: 2,
        version: 0,
        reserved: 0,
    };
    let array_value = Value::from_obj(
        NonNull::new(&raw mut array.header).expect("non-null"),
        ObjType::Array,
    );
    assert_eq!(
        bind_destructuring(array_pattern, array_value).expect("array binding"),
        vec![
            ("first".to_string(), Value::from_i48(3)),
            ("second".to_string(), Value::from_i48(4)),
        ]
    );
    array.len = 1;
    assert_pattern_failure(bind_destructuring(array_pattern, array_value));
    assert_eq!(array.len, 1);
    assert_pattern_failure(bind_destructuring(array_pattern, Value::from_i48(1)));

    let struct_pattern = &find_var(&module, "x").pattern;
    let mut field_descs = [
        FieldDesc::new(x_name.as_ptr(), null_mut()),
        FieldDesc::new(y_name.as_ptr(), null_mut()),
    ];
    let mut point_type = ObjStructType {
        header: GcHeader::new(ObjType::StructType, 0),
        name: point_name.as_ptr(),
        fields: field_descs.as_mut_ptr(),
        methods: null_mut(),
        field_count: 2,
        reserved: [0; 6],
    };
    let mut instance = ObjStruct::new(
        &mut alloc,
        &mut all_objects,
        0,
        NonNull::new(&raw mut point_type).expect("non-null"),
    )
    .expect("struct instance");
    // SAFETY: `instance` was just allocated and is uniquely owned by this test.
    unsafe {
        instance
            .as_mut()
            .fields_mut()
            .copy_from_slice(&[Value::from_i48(5), Value::from_i48(6)]);
    }
    let struct_value = Value::from_obj(instance.cast::<GcHeader>(), ObjType::Struct);
    assert_eq!(
        bind_destructuring(struct_pattern, struct_value).expect("struct binding"),
        vec![
            ("x".to_string(), Value::from_i48(5)),
            ("y".to_string(), Value::from_i48(6)),
        ]
    );
    assert_pattern_failure(bind_destructuring(struct_pattern, Value::NIL));

    // SAFETY: Every object on `all_objects` was allocated through `alloc` by
    // the interning pool, tuple constructor, or struct constructor.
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
                ObjType::Tuple => {
                    let tuple = current.cast::<ObjTuple>();
                    let bytes = ObjTuple::alloc_size((*tuple).len as usize);
                    alloc.free_bytes(current.cast::<u8>(), bytes);
                }
                ObjType::Struct => {
                    let instance = current.cast::<ObjStruct>();
                    let field_count = if (*instance).ty.is_null() {
                        0
                    } else {
                        (*(*instance).ty).field_count as usize
                    };
                    let bytes = ObjStruct::alloc_size(field_count);
                    alloc.free_bytes(current.cast::<u8>(), bytes);
                }
                _ => {}
            }
            current = next;
        }
    }
    pool.clear_buckets(&mut alloc);
    assert_eq!(alloc.bytes_allocated, 0);
}
