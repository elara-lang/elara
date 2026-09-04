mod common;

use common::parse_ok;
use elara::ast::{Module, Pattern, PatternKind, StmtKind, VarDecl};
use elara::compiler::{
    bind_destructuring, bind_destructuring_with_types, compile_module, validate_pattern,
};
use elara::gc::GcAllocator;
use elara::parser::parse_module;
use elara::status::ElaraStatus;
use elara::types::resolve_module;
use elara::value::{GcHeader, ObjTuple, ObjType, Value};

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
fn alternative_patterns_require_identical_bindings_and_try_left_to_right() {
    let module = parse_ok(
        "let tuple = (1, 2)\n\
let (a, _) | (_, a) = tuple\n\
let (b, 1) | (b, 2) = tuple\n\
let (c: int) | (c: float) = 5\n\
let (d, 1) | (d, 2) | (d, 3) = tuple\n",
    );
    let types = resolve_module(&module).expect("types resolve");
    compile_module(&module).expect("alternative patterns compile");

    for (source, _) in [
        ("let (a, b) | (a, c) = value\n", "mismatch"),
        ("let (a, _) | b = value\n", "mismatch"),
    ] {
        let error = parse_module(source).expect_err("mismatched alternatives must fail");
        assert_eq!(error.status, ElaraStatus::ErrSyntax, "source={source}");
        assert_eq!(
            error.message, "Alternative patterns must bind the same names",
            "source={source}"
        );
    }

    let left = parse_ok("let left = value\n");
    let right = parse_ok("let (a, b) = value\n");
    let left_pattern = &find_var(&left, "left").pattern;
    let right_pattern = &find_var(&right, "a").pattern;
    let mismatched = Pattern {
        kind: PatternKind::Or(vec![left_pattern.clone(), right_pattern.clone()]),
        span: left_pattern.span,
    };
    let error = validate_pattern(&mismatched, &types)
        .expect_err("compiler validation must reject mismatched alternatives");
    assert_eq!(error.status, ElaraStatus::ErrSyntax);
    assert_eq!(
        error.message,
        "Alternative patterns must bind the same names"
    );

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = core::ptr::null_mut();

    let one_two = ObjTuple::from_values(
        &mut alloc,
        &mut all_objects,
        0,
        &[Value::from_i48(1), Value::from_i48(2)],
    )
    .expect("(1, 2)");
    let one_two_value = Value::from_obj(one_two.cast::<GcHeader>(), ObjType::Tuple);
    let nine_two = ObjTuple::from_values(
        &mut alloc,
        &mut all_objects,
        0,
        &[Value::from_i48(9), Value::from_i48(2)],
    )
    .expect("(9, 2)");
    let nine_two_value = Value::from_obj(nine_two.cast::<GcHeader>(), ObjType::Tuple);
    let nine_three = ObjTuple::from_values(
        &mut alloc,
        &mut all_objects,
        0,
        &[Value::from_i48(9), Value::from_i48(3)],
    )
    .expect("(9, 3)");
    let nine_three_value = Value::from_obj(nine_three.cast::<GcHeader>(), ObjType::Tuple);
    let nine_four = ObjTuple::from_values(
        &mut alloc,
        &mut all_objects,
        0,
        &[Value::from_i48(9), Value::from_i48(4)],
    )
    .expect("(9, 4)");
    let nine_four_value = Value::from_obj(nine_four.cast::<GcHeader>(), ObjType::Tuple);

    let first_alt_pattern = &find_var(&module, "a").pattern;
    assert_eq!(
        bind_destructuring(first_alt_pattern, one_two_value).expect("first alternative wins"),
        vec![("a".to_string(), Value::from_i48(1))]
    );

    let second_alt_pattern = &find_var(&module, "b").pattern;
    assert_eq!(
        bind_destructuring(second_alt_pattern, nine_two_value).expect("second alternative wins"),
        vec![("b".to_string(), Value::from_i48(9))]
    );
    assert_pattern_failure(bind_destructuring(second_alt_pattern, nine_four_value));

    let third_alt_pattern = &find_var(&module, "d").pattern;
    assert_eq!(
        bind_destructuring(third_alt_pattern, nine_three_value).expect("third alternative wins"),
        vec![("d".to_string(), Value::from_i48(9))]
    );
    assert_pattern_failure(bind_destructuring(third_alt_pattern, nine_four_value));

    let typed_pattern = &find_var(&module, "c").pattern;
    assert_eq!(
        bind_destructuring_with_types(typed_pattern, Value::from_i48(5), Some(&types))
            .expect("int alternative"),
        vec![("c".to_string(), Value::from_i48(5))]
    );
    assert_eq!(
        bind_destructuring_with_types(typed_pattern, Value::from_f64(1.5), Some(&types))
            .expect("float alternative"),
        vec![("c".to_string(), Value::from_f64(1.5))]
    );
    assert_pattern_failure(bind_destructuring_with_types(
        typed_pattern,
        Value::TRUE,
        Some(&types),
    ));

    // SAFETY: Every object on `all_objects` was allocated through `alloc` by
    // tuple constructors.
    unsafe {
        let mut current = all_objects;
        while !current.is_null() {
            let next = (*current).next;
            if (*current).obj_type == ObjType::Tuple {
                let tuple = current.cast::<ObjTuple>();
                let bytes = ObjTuple::alloc_size((*tuple).len as usize);
                alloc.free_bytes(current.cast::<u8>(), bytes);
            }
            current = next;
        }
    }
    assert_eq!(alloc.bytes_allocated, 0);
}
