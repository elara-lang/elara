mod common;

use core::ptr::{NonNull, null_mut};

use common::parse_ok;
use elara::ast::{ExportItem, ExprKind, FnDecl, Module, Pattern, PatternKind, StmtKind, VarDecl};
use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::types::{
    check_binding, check_call_arguments, check_enum_construction, check_method_self,
    check_pattern_binding, check_return, check_struct_construction, check_struct_field_assignment,
    pattern_binding_matches, resolve_module, value_type_name,
};
use elara::value::{
    GcHeader, InternPool, ObjEnum, ObjEnumType, ObjString, ObjStruct, ObjStructType, ObjTuple,
    ObjType, Value,
};

fn find_fn<'a>(module: &'a Module, name: &str) -> &'a FnDecl {
    for statement in &module.statements {
        match &statement.kind {
            StmtKind::Fn(decl) if decl.name == name => return decl,
            StmtKind::Export(export) => {
                if let ExportItem::Fn(decl) = &export.item
                    && decl.name == name
                {
                    return decl;
                }
            }
            _ => {}
        }
    }
    panic!("missing function {name}");
}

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

fn assert_runtime_error(result: Result<(), elara::types::RuntimeTypeError>, message: &str) {
    let error = result.expect_err("expected runtime type error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

#[test]
fn runtime_checks_enforce_annotations_on_bindings_calls_fields_and_returns() {
    let source = "\
type Id = int\n\
type Point = struct { x: int, label: string }\n\
type Shape = enum { Circle(radius: float), None }\n\
fn add(a: int, b: int) -> int { return a + b }\n\
fn maybe() -> int? = nil\n\
fn loose(a, b) = a + b\n\
fn Point:shift(dx: int) -> Point { return self }\n\
let x: int = 1\n\
let maybe_value: int? = nil\n\
let anything: any = 1\n\
let pair: (int, string) = (1, \"a\")\n\
let p: Point = Point { x: 1, label: \"a\" }\n\
let s: Shape = Shape.None\n\
let (first: int, second) = (1, 2)\n\
let plain = 1\n\
let f = fn(v: int) -> int = v\n";
    let module = parse_ok(source);
    let types = resolve_module(&module).expect("type declarations resolve");

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let point_name = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"Point")
        .expect("Point name");
    let shape_name = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"Shape")
        .expect("Shape name");

    let mut point_type = ObjStructType {
        header: GcHeader::new(ObjType::StructType, 0),
        name: point_name.as_ptr(),
        fields: null_mut(),
        methods: null_mut(),
        field_count: 0,
        reserved: [0; 6],
    };
    let mut shape_type = ObjEnumType {
        header: GcHeader::new(ObjType::EnumType, 0),
        name: shape_name.as_ptr(),
        variants: null_mut(),
        methods: null_mut(),
        variant_count: 0,
        reserved: [0; 6],
    };
    let mut point_instance = ObjStruct {
        header: GcHeader::new(ObjType::Struct, 0),
        ty: &raw mut point_type,
    };
    let mut shape_instance = ObjEnum {
        header: GcHeader::new(ObjType::Enum, 0),
        ty: &raw mut shape_type,
        variant: 0,
        reserved: 0,
    };
    let point_value = Value::from_obj(
        NonNull::new(&raw mut point_instance.header).expect("non-null"),
        ObjType::Struct,
    );
    let shape_value = Value::from_obj(
        NonNull::new(&raw mut shape_instance.header).expect("non-null"),
        ObjType::Enum,
    );
    let pair_string = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"ok")
        .expect("pair string");
    let pair_string_value = Value::from_obj(pair_string.cast::<GcHeader>(), ObjType::String);
    let good_tuple = ObjTuple::from_values(
        &mut alloc,
        &mut all_objects,
        0,
        &[Value::from_i48(1), pair_string_value],
    )
    .expect("good tuple");
    let bad_tuple = ObjTuple::from_values(
        &mut alloc,
        &mut all_objects,
        0,
        &[Value::from_i48(1), Value::from_i48(2)],
    )
    .expect("bad tuple");
    let good_tuple_value = Value::from_obj(good_tuple.cast::<GcHeader>(), ObjType::Tuple);
    let bad_tuple_value = Value::from_obj(bad_tuple.cast::<GcHeader>(), ObjType::Tuple);

    let x_var = find_var(&module, "x");
    assert!(check_binding(Value::from_i48(7), x_var.type_ann.as_ref(), &types).is_ok());
    assert_runtime_error(
        check_binding(Value::from_f64(7.0), x_var.type_ann.as_ref(), &types),
        "Type mismatch: expected int, got float",
    );
    let maybe_var = find_var(&module, "maybe_value");
    assert!(check_binding(Value::NIL, maybe_var.type_ann.as_ref(), &types).is_ok());
    assert!(check_binding(Value::from_i48(1), maybe_var.type_ann.as_ref(), &types).is_ok());
    assert_runtime_error(
        check_binding(Value::from_bool(true), maybe_var.type_ann.as_ref(), &types),
        "Type mismatch: expected int?, got bool",
    );
    let anything_var = find_var(&module, "anything");
    assert!(check_binding(Value::from_f64(2.5), anything_var.type_ann.as_ref(), &types).is_ok());
    let plain_var = find_var(&module, "plain");
    assert!(check_binding(Value::from_f64(2.5), plain_var.type_ann.as_ref(), &types).is_ok());
    let alias = types.resolve_alias("Id").expect("Id alias");
    assert_runtime_error(
        check_binding(Value::from_f64(2.5), Some(alias), &types),
        "Type mismatch: expected int, got float",
    );

    let pair_var = find_var(&module, "pair");
    assert!(check_binding(good_tuple_value, pair_var.type_ann.as_ref(), &types).is_ok());
    assert_runtime_error(
        check_binding(bad_tuple_value, pair_var.type_ann.as_ref(), &types),
        "Type mismatch: expected (int, string), got (int, int)",
    );
    let point_var = find_var(&module, "p");
    assert!(check_binding(point_value, point_var.type_ann.as_ref(), &types).is_ok());
    assert_runtime_error(
        check_binding(Value::from_i48(1), point_var.type_ann.as_ref(), &types),
        "Type mismatch: expected Point, got int",
    );
    assert_runtime_error(
        check_binding(shape_value, point_var.type_ann.as_ref(), &types),
        "Type mismatch: expected Point, got Shape",
    );
    let shape_var = find_var(&module, "s");
    assert!(check_binding(shape_value, shape_var.type_ann.as_ref(), &types).is_ok());

    let add = find_fn(&module, "add");
    assert!(
        check_call_arguments(
            &add.params,
            &[Value::from_i48(1), Value::from_i48(2)],
            &types
        )
        .is_ok()
    );
    assert_runtime_error(
        check_call_arguments(
            &add.params,
            &[Value::from_i48(1), Value::from_f64(2.0)],
            &types,
        ),
        "Type mismatch: expected int, got float",
    );
    assert!(check_return(Value::from_i48(3), add.return_type.as_ref(), &types).is_ok());
    assert_runtime_error(
        check_return(Value::from_bool(true), add.return_type.as_ref(), &types),
        "Type mismatch: expected int, got bool",
    );
    let maybe_fn = find_fn(&module, "maybe");
    assert!(check_return(Value::NIL, maybe_fn.return_type.as_ref(), &types).is_ok());
    assert!(check_return(Value::from_i48(1), maybe_fn.return_type.as_ref(), &types).is_ok());
    assert_runtime_error(
        check_return(Value::from_f64(1.5), maybe_fn.return_type.as_ref(), &types),
        "Type mismatch: expected int?, got float",
    );
    let loose = find_fn(&module, "loose");
    assert!(
        check_call_arguments(
            &loose.params,
            &[Value::from_f64(1.5), Value::from_bool(true)],
            &types
        )
        .is_ok()
    );
    assert!(check_return(Value::from_f64(1.5), loose.return_type.as_ref(), &types).is_ok());
    let shift = find_fn(&module, "shift");
    let method_type = shift.method_type.as_deref().expect("method type");
    assert!(check_method_self(point_value, method_type, &types).is_ok());
    assert_runtime_error(
        check_method_self(Value::from_i48(1), method_type, &types),
        "Type mismatch: expected Point, got int",
    );

    let function_var = find_var(&module, "f");
    let init = function_var.init.as_ref().expect("initializer");
    let ExprKind::Function(literal) = &init.kind else {
        panic!("expected function literal");
    };
    assert!(check_call_arguments(&literal.params, &[Value::from_i48(1)], &types).is_ok());
    assert_runtime_error(
        check_call_arguments(&literal.params, &[Value::from_bool(true)], &types),
        "Type mismatch: expected int, got bool",
    );
    assert_runtime_error(
        check_return(Value::from_bool(true), literal.return_type.as_ref(), &types),
        "Type mismatch: expected int, got bool",
    );

    assert!(
        check_struct_construction(
            "Point",
            &[("x", Value::from_i48(1)), ("label", pair_string_value)],
            &types
        )
        .is_ok()
    );
    assert_runtime_error(
        check_struct_construction(
            "Point",
            &[("x", Value::from_f64(1.0)), ("label", Value::from_i48(2))],
            &types,
        ),
        "Type mismatch: expected int, got float",
    );
    assert_runtime_error(
        check_struct_construction(
            "Point",
            &[("x", Value::from_i48(1)), ("label", Value::from_i48(2))],
            &types,
        ),
        "Type mismatch: expected string, got int",
    );
    assert!(check_struct_field_assignment(Value::from_i48(9), "Point", "x", &types).is_ok());
    assert_runtime_error(
        check_struct_field_assignment(Value::from_f64(9.0), "Point", "x", &types),
        "Type mismatch: expected int, got float",
    );
    assert_runtime_error(
        check_struct_field_assignment(Value::from_bool(true), "Point", "label", &types),
        "Type mismatch: expected string, got bool",
    );
    assert!(check_enum_construction("Shape", "Circle", &[Value::from_f64(1.5)], &types).is_ok());
    assert_runtime_error(
        check_enum_construction("Shape", "Circle", &[Value::from_i48(1)], &types),
        "Type mismatch: expected float, got int",
    );
    assert!(check_enum_construction("Shape", "None", &[], &types).is_ok());

    let pattern_var = find_var(&module, "first");
    let PatternKind::Tuple(elements) = &pattern_var.pattern.kind else {
        panic!("expected tuple pattern");
    };
    let first_annotation = match &elements[0].kind {
        PatternKind::Ident { ty: Some(ty), .. } => ty,
        _ => panic!("expected annotated pattern binding"),
    };
    assert!(check_pattern_binding(Value::from_i48(1), Some(first_annotation), &types).is_ok());
    assert_runtime_error(
        check_pattern_binding(Value::from_f64(1.0), Some(first_annotation), &types),
        "Type mismatch: expected int, got float",
    );
    assert!(pattern_binding_matches(
        Value::from_i48(1),
        Some(first_annotation),
        &types
    ));
    assert!(!pattern_binding_matches(
        Value::from_f64(1.0),
        Some(first_annotation),
        &types
    ));
    assert!(check_pattern_binding(Value::from_f64(1.0), None, &types).is_ok());

    assert_eq!(value_type_name(Value::NIL), "nil");
    assert_eq!(value_type_name(Value::from_i48(1)), "int");
    assert_eq!(value_type_name(Value::from_f64(1.0)), "float");
    assert_eq!(value_type_name(point_value), "Point");
    assert_eq!(value_type_name(shape_value), "Shape");
    assert_eq!(value_type_name(bad_tuple_value), "(int, int)");

    // SAFETY: Every object on `all_objects` was allocated through `alloc` by
    // the interning pool or tuple constructors.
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
                _ => {}
            }
            current = next;
        }
    }
    pool.clear_buckets(&mut alloc);
    assert_eq!(alloc.bytes_allocated, 0);
}
