use core::ptr::{NonNull, null_mut};

use crate::common::parse_ok;
use elara::ast::{Module, Pattern, PatternKind, StmtKind, VarDecl};
use elara::compiler::{bind_destructuring, compile_module};
use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{
    FieldDesc, GcHeader, InternPool, ObjEnum, ObjEnumType, ObjString, ObjStruct, ObjStructType,
    ObjType, Value, VariantDesc,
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

pub fn check_struct_and_enum_patterns(
    module: &Module,
    alloc: &mut GcAllocator,
    all_objects: &mut *mut GcHeader,
    pool: &mut InternPool,
) {
    let point_name = pool
        .new_string(alloc, all_objects, 0, b"Point")
        .expect("Point");
    let x_name = pool.new_string(alloc, all_objects, 0, b"x").expect("x");
    let y_name = pool.new_string(alloc, all_objects, 0, b"y").expect("y");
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
    let mut point = ObjStruct::new(
        alloc,
        all_objects,
        0,
        NonNull::new(&raw mut point_type).expect("non-null"),
    )
    .expect("point");
    // SAFETY: `point` was just allocated and is uniquely owned by this test.
    unsafe {
        point
            .as_mut()
            .fields_mut()
            .copy_from_slice(&[Value::from_i48(5), Value::from_i48(6)]);
    }
    let point_value = Value::from_obj(point.cast::<GcHeader>(), ObjType::Struct);
    assert_eq!(
        bind_destructuring(&find_var(module, "x").pattern, point_value).expect("struct fields"),
        vec![
            ("x".to_string(), Value::from_i48(5)),
            ("y".to_string(), Value::from_i48(6)),
        ]
    );
    assert_eq!(
        bind_destructuring(&find_var(module, "px").pattern, point_value)
            .expect("struct fields with rest"),
        vec![("px".to_string(), Value::from_i48(5))]
    );
    assert_pattern_failure(bind_destructuring(
        &find_var(module, "x").pattern,
        Value::NIL,
    ));

    let shape_name = pool
        .new_string(alloc, all_objects, 0, b"Shape")
        .expect("Shape");
    let circle_name = pool
        .new_string(alloc, all_objects, 0, b"Circle")
        .expect("Circle");
    let radius_name = pool
        .new_string(alloc, all_objects, 0, b"radius")
        .expect("radius");
    let rect_name = pool
        .new_string(alloc, all_objects, 0, b"Rect")
        .expect("Rect");
    let width_name = pool
        .new_string(alloc, all_objects, 0, b"width")
        .expect("width");
    let height_name = pool
        .new_string(alloc, all_objects, 0, b"height")
        .expect("height");
    let none_name = pool
        .new_string(alloc, all_objects, 0, b"None")
        .expect("None");
    let mut circle_fields = [FieldDesc::new(radius_name.as_ptr(), null_mut())];
    let mut rect_fields = [
        FieldDesc::new(width_name.as_ptr(), null_mut()),
        FieldDesc::new(height_name.as_ptr(), null_mut()),
    ];
    let mut variants = [
        VariantDesc::new(circle_name.as_ptr(), circle_fields.as_mut_ptr(), 1),
        VariantDesc::new(rect_name.as_ptr(), rect_fields.as_mut_ptr(), 2),
        VariantDesc::new(none_name.as_ptr(), null_mut(), 0),
    ];
    let mut shape_type = ObjEnumType {
        header: GcHeader::new(ObjType::EnumType, 0),
        name: shape_name.as_ptr(),
        variants: variants.as_mut_ptr(),
        methods: null_mut(),
        variant_count: 3,
        reserved: [0; 6],
    };
    let shape_type_ptr = NonNull::new(&raw mut shape_type).expect("non-null");
    let mut circle = ObjEnum::new(alloc, all_objects, 0, shape_type_ptr, 0).expect("Circle");
    // SAFETY: `circle` was just allocated and is uniquely owned by this test.
    unsafe {
        circle
            .as_mut()
            .fields_mut()
            .copy_from_slice(&[Value::from_f64(1.5)]);
    }
    let circle_value = Value::from_obj(circle.cast::<GcHeader>(), ObjType::Enum);
    let none = ObjEnum::new(alloc, all_objects, 0, shape_type_ptr, 2).expect("None");
    let none_value = Value::from_obj(none.cast::<GcHeader>(), ObjType::Enum);

    assert_eq!(
        bind_destructuring(&find_var(module, "r1").pattern, circle_value)
            .expect("positional enum payload"),
        vec![("r1".to_string(), Value::from_f64(1.5))]
    );
    assert_eq!(
        bind_destructuring(&find_var(module, "r2").pattern, circle_value)
            .expect("named enum payload"),
        vec![("r2".to_string(), Value::from_f64(1.5))]
    );
    let unit_pattern = find_var_with_pattern(module, |pattern| {
        matches!(
            &pattern.kind,
            PatternKind::Enum { variant, payload: elara::ast::EnumPatternPayload::Unit, .. }
                if variant == "None"
        )
    });
    assert!(
        bind_destructuring(&unit_pattern.pattern, none_value)
            .expect("unit enum pattern")
            .is_empty()
    );
    assert_pattern_failure(bind_destructuring(&unit_pattern.pattern, circle_value));
    assert_pattern_failure(bind_destructuring(
        &find_var(module, "r1").pattern,
        none_value,
    ));
    assert_pattern_failure(bind_destructuring(
        &find_var(module, "r1").pattern,
        Value::from_i48(1),
    ));

    let mut kept_head: *mut GcHeader = null_mut();
    let mut current = *all_objects;
    // SAFETY: Every object on `all_objects` was allocated through `alloc` by
    // the interning pool, struct, or enum constructors, and the stack
    // descriptors used here remain live until this function returns.
    unsafe {
        while !current.is_null() {
            let next = (*current).next;
            match (*current).obj_type {
                ObjType::String => {
                    let string = current.cast::<ObjString>();
                    let bytes = ObjString::alloc_size((*string).byte_len as usize);
                    alloc.free_bytes(current.cast::<u8>(), bytes);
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
                _ => {
                    (*current).next = kept_head;
                    kept_head = current;
                }
            }
            current = next;
        }
    }
    *all_objects = kept_head;
    pool.clear_buckets(alloc);
}

pub fn check_diagnostics() {
    assert_compile_error(
        "let Missing { x } = value\n",
        ElaraStatus::ErrType,
        "Unknown type 'Missing'",
    );
    assert_compile_error(
        "type Shape = enum { A }\nlet Shape { x } = value\n",
        ElaraStatus::ErrType,
        "Shape is not a struct",
    );
    assert_compile_error(
        "type Point = struct { x: int }\nlet Point { y, .. } = value\n",
        ElaraStatus::ErrType,
        "Unknown field 'y' for type 'Point'",
    );
    assert_compile_error(
        "type Point = struct { x: int, y: int }\nlet Point { x } = value\n",
        ElaraStatus::ErrType,
        "Struct pattern must mention every field or use '..'",
    );
    assert_compile_error(
        "type Point = struct { x: int }\nlet Point { x, x } = value\n",
        ElaraStatus::ErrSyntax,
        "Duplicate field 'x' in pattern",
    );
    assert_compile_error(
        "type Point = struct { x: int }\nlet Point.A = value\n",
        ElaraStatus::ErrType,
        "Point is not an enum",
    );
    assert_compile_error(
        "type Shape = enum { A }\nlet Shape.B = value\n",
        ElaraStatus::ErrType,
        "Unknown variant 'B' for type 'Shape'",
    );
    assert_compile_error(
        "type Shape = enum { V(x: int) }\nlet Shape.V = value\n",
        ElaraStatus::ErrSyntax,
        "Variant 'V' expects 1 fields, got 0",
    );
    assert_compile_error(
        "type Shape = enum { V(x: int) }\nlet Shape.V(1, 2) = value\n",
        ElaraStatus::ErrSyntax,
        "Variant 'V' expects 1 fields, got 2",
    );
    assert_compile_error(
        "type Shape = enum { V(x: int) }\nlet Shape.V { y, .. } = value\n",
        ElaraStatus::ErrType,
        "Unknown field 'y' for type 'Shape'",
    );
    assert_compile_error(
        "type Shape = enum { V(x: int) }\nlet Shape.V { } = value\n",
        ElaraStatus::ErrType,
        "Struct pattern must mention every field or use '..'",
    );
}

fn assert_compile_error(source: &str, status: ElaraStatus, message: &str) {
    let module = parse_ok(source);
    let error = compile_module(&module).expect_err("pattern must fail validation");
    assert_eq!(error.status, status, "source={source}");
    assert_eq!(error.message, message, "source={source}");
}
