mod common;

use common::parse_ok;
use elara::ast::{ExprKind, Module, Pattern, PatternKind, StmtKind, VarDecl};
use elara::compiler::{
    MatchAllocator, bind_destructuring_with_types, compile_module, construct_tuple,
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

fn tuple_values(value: Value) -> Vec<Value> {
    // SAFETY: The test only calls this on values known to be tuples.
    let tuple = unsafe { &*value.as_obj().cast::<ObjTuple>() };
    tuple.values().to_vec()
}

#[test]
fn tuples_group_and_destructure_with_correct_arities() {
    let module = parse_ok(
        "let grouped = (1)\n\
let one = (1,)\n\
let many = (1, 2, 3)\n\
let pair = (7, 8)\n\
let (a, b) = pair\n\
let (only,) = one\n",
    );
    let types = resolve_module(&module).expect("types resolve");
    compile_module(&module).expect("tuples compile");

    let grouped = find_var(&module, "grouped");
    let grouped_init = grouped.init.as_ref().expect("grouped init");
    assert!(matches!(
        grouped_init.kind,
        ExprKind::Literal(elara::ast::Literal::Int(1))
    ));
    let one_init = find_var(&module, "one").init.as_ref().expect("one init");
    let ExprKind::Tuple(one_elements) = &one_init.kind else {
        panic!("expected 1-tuple");
    };
    assert_eq!(one_elements.len(), 1);
    let many_init = find_var(&module, "many").init.as_ref().expect("many init");
    let ExprKind::Tuple(many_elements) = &many_init.kind else {
        panic!("expected 3-tuple");
    };
    assert_eq!(many_elements.len(), 3);

    let parse_error = parse_module("let bad = (...arr,)\n").expect_err("spread in tuple");
    assert_eq!(parse_error.status, ElaraStatus::ErrSyntax);
    assert_eq!(
        parse_error.message,
        "Spread is only valid in calls and array literals"
    );

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = core::ptr::null_mut();
    let mut allocator = MatchAllocator {
        alloc: &mut alloc,
        all_objects: &mut all_objects,
        gc_color: 0,
    };
    let one_tuple = construct_tuple(&[Value::from_i48(1)], &mut allocator).expect("1-tuple");
    let many_tuple = construct_tuple(
        &[Value::from_i48(1), Value::from_i48(2), Value::from_i48(3)],
        &mut allocator,
    )
    .expect("3-tuple");
    let pair_tuple = construct_tuple(&[Value::from_i48(7), Value::from_i48(8)], &mut allocator)
        .expect("2-tuple");
    assert_eq!(tuple_values(one_tuple), vec![Value::from_i48(1)]);
    assert_eq!(
        tuple_values(many_tuple),
        vec![Value::from_i48(1), Value::from_i48(2), Value::from_i48(3)]
    );
    assert_eq!(
        tuple_values(pair_tuple),
        vec![Value::from_i48(7), Value::from_i48(8)]
    );

    let pair_pattern = &find_var(&module, "a").pattern;
    assert_eq!(
        bind_destructuring_with_types(pair_pattern, pair_tuple, Some(&types))
            .expect("2-tuple destructure"),
        vec![
            ("a".to_string(), Value::from_i48(7)),
            ("b".to_string(), Value::from_i48(8)),
        ]
    );
    let error = bind_destructuring_with_types(pair_pattern, one_tuple, Some(&types))
        .expect_err("wrong arity");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "Pattern match failed");
    let error = bind_destructuring_with_types(pair_pattern, many_tuple, Some(&types))
        .expect_err("wrong arity");
    assert_eq!(error.message, "Pattern match failed");

    let one_pattern = &find_var(&module, "only").pattern;
    assert_eq!(
        bind_destructuring_with_types(one_pattern, one_tuple, Some(&types))
            .expect("1-tuple destructure"),
        vec![("only".to_string(), Value::from_i48(1))]
    );
    let error = bind_destructuring_with_types(one_pattern, pair_tuple, Some(&types))
        .expect_err("wrong 1-tuple arity");
    assert_eq!(error.message, "Pattern match failed");

    // SAFETY: Every object on `all_objects` was allocated through `alloc` by
    // tuple constructors.
    unsafe {
        let mut current = all_objects;
        while !current.is_null() {
            let next = (*current).next;
            if (*current).obj_type == ObjType::Tuple {
                let tuple = current.cast::<ObjTuple>();
                alloc.free_bytes(
                    current.cast::<u8>(),
                    ObjTuple::alloc_size((*tuple).len as usize),
                );
            }
            current = next;
        }
    }
    assert_eq!(alloc.bytes_allocated, 0);
}
