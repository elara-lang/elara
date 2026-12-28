mod common;

use common::parse_ok;
use elara::ast::{DeferBody, DeferStmt, ForStmt, Module, Pattern, PatternKind, StmtKind, VarDecl};
use elara::compiler::{PatternBindError, bind_declaration, bind_patterns};
use elara::gc::GcAllocator;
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

fn find_for<'a>(module: &'a Module, name: &str) -> &'a ForStmt {
    for statement in &module.statements {
        if let StmtKind::For(for_stmt) = &statement.kind
            && for_stmt
                .bindings
                .patterns
                .iter()
                .any(|pattern| pattern_contains(pattern, name))
        {
            return for_stmt;
        }
    }
    panic!("missing for loop {name}");
}

fn find_defer<'a>(module: &'a Module, name: &str) -> &'a DeferStmt {
    for statement in &module.statements {
        if let StmtKind::Defer(defer) = &statement.kind
            && let DeferBody::Var(var) = &defer.body
            && pattern_contains(&var.pattern, name)
        {
            return defer;
        }
    }
    panic!("missing defer {name}");
}

fn assert_pattern_failure(result: Result<Vec<(String, Value)>, PatternBindError>) {
    let error = result.expect_err("expected pattern failure");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "Pattern match failed");
}

fn assert_type_mismatch(result: Result<Vec<(String, Value)>, PatternBindError>, message: &str) {
    let error = result.expect_err("expected type mismatch");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

#[test]
fn let_var_for_patterns_report_pattern_match_failed_and_annotated_let_reports_type_mismatch() {
    let module = parse_ok(
        "let annotated: int = 1\n\
var mutable_annotated: int = 2\n\
let maybe: int? = nil\n\
let (typed_pair: int, plain_pair) = pair\n\
let (first_ok: int, second_typed: int) = pair\n\
var (var_a, var_b) = pair\n\
for (single_a: int, single_b) in points {\n\
}\n\
for key, (a, b) in entries {\n\
}\n\
defer let (deferred_a: int, deferred_b) = pair\n",
    );
    let types = resolve_module(&module).expect("types resolve");

    let annotated = find_var(&module, "annotated");
    assert!(annotated.type_ann.is_some());
    assert_type_mismatch(
        bind_declaration(annotated, Value::from_f64(1.5), &types, None),
        "Type mismatch: expected int, got float",
    );
    assert_eq!(
        bind_declaration(annotated, Value::from_i48(4), &types, None).expect("annotated let"),
        vec![("annotated".to_string(), Value::from_i48(4))]
    );

    let mutable = find_var(&module, "mutable_annotated");
    assert_type_mismatch(
        bind_declaration(mutable, Value::TRUE, &types, None),
        "Type mismatch: expected int, got bool",
    );
    assert_eq!(
        bind_declaration(mutable, Value::from_i48(2), &types, None).expect("annotated var"),
        vec![("mutable_annotated".to_string(), Value::from_i48(2))]
    );

    let maybe = find_var(&module, "maybe");
    assert_eq!(
        bind_declaration(maybe, Value::NIL, &types, None).expect("optional nil"),
        vec![("maybe".to_string(), Value::NIL)]
    );
    assert_type_mismatch(
        bind_declaration(maybe, Value::from_f64(2.5), &types, None),
        "Type mismatch: expected int?, got float",
    );

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = core::ptr::null_mut();
    let good_pair = ObjTuple::from_values(
        &mut alloc,
        &mut all_objects,
        0,
        &[Value::from_i48(1), Value::from_i48(2)],
    )
    .expect("good pair");
    let good_pair = Value::from_obj(good_pair.cast::<GcHeader>(), ObjType::Tuple);
    let bad_first = ObjTuple::from_values(
        &mut alloc,
        &mut all_objects,
        0,
        &[Value::from_f64(1.5), Value::from_i48(2)],
    )
    .expect("bad first");
    let bad_first = Value::from_obj(bad_first.cast::<GcHeader>(), ObjType::Tuple);
    let bad_second = ObjTuple::from_values(
        &mut alloc,
        &mut all_objects,
        0,
        &[Value::from_i48(1), Value::from_f64(1.5)],
    )
    .expect("bad second");
    let bad_second = Value::from_obj(bad_second.cast::<GcHeader>(), ObjType::Tuple);

    let typed_pair = find_var(&module, "typed_pair");
    assert!(typed_pair.type_ann.is_none());
    assert_pattern_failure(bind_declaration(typed_pair, bad_first, &types, None));
    assert_eq!(
        bind_declaration(typed_pair, good_pair, &types, None).expect("typed tuple pattern"),
        vec![
            ("typed_pair".to_string(), Value::from_i48(1)),
            ("plain_pair".to_string(), Value::from_i48(2)),
        ]
    );

    let partial = find_var(&module, "second_typed");
    assert_pattern_failure(bind_declaration(partial, bad_second, &types, None));
    assert_eq!(
        bind_declaration(partial, good_pair, &types, None).expect("commit on success"),
        vec![
            ("first_ok".to_string(), Value::from_i48(1)),
            ("second_typed".to_string(), Value::from_i48(2)),
        ]
    );

    let var_pattern = find_var(&module, "var_a");
    assert_pattern_failure(bind_declaration(
        var_pattern,
        Value::from_i48(1),
        &types,
        None,
    ));
    assert_eq!(
        bind_declaration(var_pattern, good_pair, &types, None).expect("var pattern"),
        vec![
            ("var_a".to_string(), Value::from_i48(1)),
            ("var_b".to_string(), Value::from_i48(2)),
        ]
    );

    let single_for = find_for(&module, "single_a");
    assert_pattern_failure(bind_patterns(
        &single_for.bindings.patterns,
        &[bad_first],
        &types,
        None,
    ));
    assert_eq!(
        bind_patterns(&single_for.bindings.patterns, &[good_pair], &types, None,)
            .expect("for pattern"),
        vec![
            ("single_a".to_string(), Value::from_i48(1)),
            ("single_b".to_string(), Value::from_i48(2)),
        ]
    );

    let pair_for = find_for(&module, "key");
    assert_pattern_failure(bind_patterns(
        &pair_for.bindings.patterns,
        &[Value::from_i48(0), Value::NIL],
        &types,
        None,
    ));
    assert_eq!(
        bind_patterns(
            &pair_for.bindings.patterns,
            &[Value::from_i48(0), good_pair],
            &types,
            None,
        )
        .expect("for key/value patterns"),
        vec![
            ("key".to_string(), Value::from_i48(0)),
            ("a".to_string(), Value::from_i48(1)),
            ("b".to_string(), Value::from_i48(2)),
        ]
    );

    let defer = find_defer(&module, "deferred_a");
    let DeferBody::Var(defer_var) = &defer.body else {
        panic!("expected defer binding");
    };
    assert_pattern_failure(bind_declaration(defer_var, bad_first, &types, None));
    assert_eq!(
        bind_declaration(defer_var, good_pair, &types, None).expect("defer pattern"),
        vec![
            ("deferred_a".to_string(), Value::from_i48(1)),
            ("deferred_b".to_string(), Value::from_i48(2)),
        ]
    );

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
