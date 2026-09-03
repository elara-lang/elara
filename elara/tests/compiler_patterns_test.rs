mod common;
mod compiler_pattern_cases;

use core::mem::size_of;
use core::ptr::{NonNull, null_mut};

use common::parse_ok;
use elara::ast::{Module, Pattern, PatternKind, StmtKind, VarDecl};
use elara::compiler::{
    MatchAllocator, bind_destructuring, bind_destructuring_with_allocator, compile_module,
};
use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{
    GcHeader, InternPool, ObjArray, ObjEnum, ObjString, ObjStruct, ObjTuple, ObjType, Value,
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

fn find_var_with_pattern(module: &Module, predicate: impl Fn(&Pattern) -> bool) -> &VarDecl {
    for statement in &module.statements {
        if let StmtKind::Var(var) = &statement.kind
            && predicate(&var.pattern)
        {
            return var;
        }
    }
    panic!("missing pattern binding");
}

fn assert_pattern_failure(result: Result<Vec<(String, Value)>, elara::compiler::PatternBindError>) {
    let error = result.expect_err("expected pattern failure");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "Pattern match failed");
}

fn array_values(value: Value) -> Vec<Value> {
    // SAFETY: The test only calls this on values known to be arrays.
    let array = unsafe { &*value.as_obj().cast::<ObjArray>() };
    if array.data.is_null() || array.len == 0 {
        return Vec::new();
    }
    // SAFETY: `data` owns `len` initialized Value slots.
    unsafe { core::slice::from_raw_parts(array.data, array.len as usize).to_vec() }
}

#[test]
fn tuple_array_struct_and_enum_patterns_bind_fields_payloads_and_rest_slices() {
    let module = parse_ok(
        "type Point = struct { x: int, y: int }\n\
type Shape = enum { Circle(radius: float), Rect(width: float, height: float), None }\n\
let tuple = (1, 2)\n\
let array = [1, 2, 3]\n\
let (a, b) = tuple\n\
let (only,) = (5,)\n\
let [first, second] = array\n\
let [head, ..tail] = array\n\
let [start, ..] = array\n\
let [..everything] = array\n\
let [..] = array\n\
let [] = array\n\
var origin = Point { x: 5, y: 6 }\n\
var shape = Shape.Circle(1.5)\n\
var shape_none = Shape.None\n\
let Point { x, y } = origin\n\
let Point { x: px, .. } = origin\n\
let Shape.Circle(r1) = shape\n\
let Shape.Circle { radius: r2 } = shape\n\
let Shape.None = shape_none\n",
    );
    let compiled = compile_module(&module).expect("tuple and array patterns compile");
    for name in [
        "a",
        "b",
        "first",
        "head",
        "tail",
        "start",
        "everything",
        "x",
        "y",
        "px",
        "r1",
        "r2",
    ] {
        let binding = compiled.binding(name).expect(name);
        assert!(!binding.mutable, "{name} must be immutable");
    }

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();

    let tuple_pattern = &find_var(&module, "a").pattern;
    let pair = ObjTuple::from_values(
        &mut alloc,
        &mut all_objects,
        0,
        &[Value::from_i48(1), Value::from_i48(2)],
    )
    .expect("pair tuple");
    let pair_value = Value::from_obj(pair.cast::<GcHeader>(), ObjType::Tuple);
    assert_eq!(
        bind_destructuring(tuple_pattern, pair_value).expect("tuple binding"),
        vec![
            ("a".to_string(), Value::from_i48(1)),
            ("b".to_string(), Value::from_i48(2)),
        ]
    );
    let single = ObjTuple::from_values(&mut alloc, &mut all_objects, 0, &[Value::from_i48(5)])
        .expect("single tuple");
    let single_value = Value::from_obj(single.cast::<GcHeader>(), ObjType::Tuple);
    assert_pattern_failure(bind_destructuring(tuple_pattern, single_value));
    assert_pattern_failure(bind_destructuring(tuple_pattern, Value::from_i48(1)));

    let one_pattern = &find_var(&module, "only").pattern;
    assert_eq!(
        bind_destructuring(one_pattern, single_value).expect("one tuple binding"),
        vec![("only".to_string(), Value::from_i48(5))]
    );
    assert_pattern_failure(bind_destructuring(one_pattern, pair_value));

    let mut array_data = [
        Value::from_i48(10),
        Value::from_i48(20),
        Value::from_i48(30),
    ];
    let mut array = ObjArray {
        header: GcHeader::new(ObjType::Array, 0),
        data: array_data.as_mut_ptr(),
        len: 3,
        capacity: 3,
        version: 0,
        reserved: 0,
    };
    let array_value = Value::from_obj(
        NonNull::new(&raw mut array.header).expect("non-null"),
        ObjType::Array,
    );

    let exact_pattern = &find_var(&module, "first").pattern;
    array.len = 2;
    assert_eq!(
        bind_destructuring(exact_pattern, array_value).expect("exact array binding"),
        vec![
            ("first".to_string(), Value::from_i48(10)),
            ("second".to_string(), Value::from_i48(20)),
        ]
    );
    array.len = 3;
    assert_eq!(array.len, 3);
    assert_pattern_failure(bind_destructuring(exact_pattern, array_value));
    assert_pattern_failure(bind_destructuring(exact_pattern, Value::from_i48(1)));

    let rest_pattern = &find_var(&module, "head").pattern;
    let mut allocator = MatchAllocator {
        alloc: &mut alloc,
        all_objects: &mut all_objects,
        gc_color: 0,
    };
    let bindings =
        bind_destructuring_with_allocator(rest_pattern, array_value, None, &mut allocator)
            .expect("rest slice binding");
    assert_eq!(bindings[0], ("head".to_string(), Value::from_i48(10)));
    let tail = bindings[1].1;
    assert_eq!(bindings[1].0, "tail");
    assert_ne!(tail, array_value);
    assert_eq!(
        array_values(tail),
        vec![Value::from_i48(20), Value::from_i48(30)]
    );

    array.len = 1;
    let bindings =
        bind_destructuring_with_allocator(rest_pattern, array_value, None, &mut allocator)
            .expect("empty rest slice");
    assert_eq!(bindings[0], ("head".to_string(), Value::from_i48(10)));
    assert!(array_values(bindings[1].1).is_empty());
    array.len = 0;
    assert_pattern_failure(bind_destructuring_with_allocator(
        rest_pattern,
        array_value,
        None,
        &mut allocator,
    ));
    array.len = 3;
    assert_eq!(array.len, 3);

    let ignore_pattern = &find_var(&module, "start").pattern;
    assert_eq!(
        bind_destructuring(ignore_pattern, array_value).expect("ignore rest binding"),
        vec![("start".to_string(), Value::from_i48(10))]
    );
    array.len = 0;
    assert_pattern_failure(bind_destructuring(ignore_pattern, array_value));
    array.len = 3;
    assert_eq!(array.len, 3);

    let copy_all_pattern = &find_var(&module, "everything").pattern;
    let bindings =
        bind_destructuring_with_allocator(copy_all_pattern, array_value, None, &mut allocator)
            .expect("copy all rest binding");
    assert_ne!(bindings[0].1, array_value);
    assert_eq!(
        array_values(bindings[0].1),
        vec![
            Value::from_i48(10),
            Value::from_i48(20),
            Value::from_i48(30),
        ]
    );

    let any_array_pattern = find_var_with_pattern(&module, |pattern| {
        matches!(
            &pattern.kind,
            PatternKind::Array { elements, rest: Some(None) } if elements.is_empty()
        )
    });
    assert!(
        bind_destructuring(&any_array_pattern.pattern, array_value)
            .expect("any array")
            .is_empty()
    );
    array.len = 0;
    assert!(
        bind_destructuring(&any_array_pattern.pattern, array_value)
            .expect("empty array")
            .is_empty()
    );

    let empty_pattern = find_var_with_pattern(&module, |pattern| {
        matches!(
            &pattern.kind,
            PatternKind::Array { elements, rest: None } if elements.is_empty()
        )
    });
    assert!(
        bind_destructuring(&empty_pattern.pattern, array_value)
            .expect("empty array pattern")
            .is_empty()
    );
    array.len = 1;
    assert_pattern_failure(bind_destructuring(&empty_pattern.pattern, array_value));
    assert_eq!(array.len, 1);

    let mut pool = InternPool::new(1);
    compiler_pattern_cases::check_struct_and_enum_patterns(
        &module,
        &mut alloc,
        &mut all_objects,
        &mut pool,
    );
    compiler_pattern_cases::check_diagnostics();

    // SAFETY: Every object on `all_objects` was allocated through `alloc` by
    // tuple, array, struct, enum, or string constructors.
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
                _ => {}
            }
            current = next;
        }
    }
    pool.clear_buckets(&mut alloc);
    assert_eq!(alloc.bytes_allocated, 0);
}
