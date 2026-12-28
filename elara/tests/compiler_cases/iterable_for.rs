use crate::common::*;

use elara::compiler::{
    CompiledExprKind, CompiledIterableBindings, CompiledLoopKind, ConstValue, LoopControlKind,
};

pub fn for_iterables_compile_and_lower_loops() {
    let source = "\
var total = 0\n\
for value in [1, 2, 3] {\n\
    total += value\n\
}\n\
for index, value in [1, 2] {\n\
    total += index + value\n\
}\n\
for key, value in { a: 1 } {\n\
    total += value\n\
}\n\
for byte in \"abc\" {\n\
    total += 1\n\
}\n\
for index, byte in \"abc\" {\n\
    total += index\n\
}\n\
for (left, right) in [(1, 2)] {\n\
    total += left\n\
}\n\
for item in [1] {\n\
    continue\n\
}\n";
    let compiled = compile_source(source).expect("iterable loops compile");
    assert_eq!(compiled.loops.len(), 7);

    let CompiledLoopKind::Iterable {
        iterable,
        bindings,
        checks_array_mutation,
        checks_table_mutation,
    } = &compiled.loops[0].kind
    else {
        panic!("expected iterable loop");
    };
    assert_eq!(iterable.kind, CompiledExprKind::Array);
    assert!(*checks_array_mutation);
    assert!(*checks_table_mutation);
    let CompiledIterableBindings::Single(bindings) = bindings else {
        panic!("expected single binding");
    };
    assert_eq!(bindings.len(), 1);
    assert_eq!(bindings[0].name, "value");
    assert_eq!(bindings[0].register, Some(2));
    assert!(!bindings[0].mutable);
    assert!(bindings[0].fresh_per_iteration);

    let CompiledLoopKind::Iterable { bindings, .. } = &compiled.loops[1].kind else {
        panic!("expected array key/value loop");
    };
    let CompiledIterableBindings::KeyValue { key, value } = bindings else {
        panic!("expected key/value bindings");
    };
    assert_eq!(key[0].name, "index");
    assert_eq!(key[0].register, Some(2));
    assert_eq!(value[0].name, "value");
    assert_eq!(value[0].register, Some(3));
    assert!(key[0].fresh_per_iteration);
    assert!(value[0].fresh_per_iteration);

    let CompiledLoopKind::Iterable {
        iterable, bindings, ..
    } = &compiled.loops[2].kind
    else {
        panic!("expected table loop");
    };
    assert_eq!(iterable.kind, CompiledExprKind::Map);
    let CompiledIterableBindings::KeyValue { key, value } = bindings else {
        panic!("expected table key/value bindings");
    };
    assert_eq!(key[0].name, "key");
    assert_eq!(value[0].name, "value");

    let CompiledLoopKind::Iterable {
        iterable, bindings, ..
    } = &compiled.loops[3].kind
    else {
        panic!("expected string loop");
    };
    assert_eq!(
        iterable.kind,
        CompiledExprKind::Literal(ConstValue::String("abc".to_string()))
    );
    let CompiledIterableBindings::Single(bindings) = bindings else {
        panic!("expected single string binding");
    };
    assert_eq!(bindings[0].name, "byte");
    assert!(!bindings[0].mutable);

    let CompiledLoopKind::Iterable {
        iterable, bindings, ..
    } = &compiled.loops[4].kind
    else {
        panic!("expected indexed string loop");
    };
    assert_eq!(
        iterable.kind,
        CompiledExprKind::Literal(ConstValue::String("abc".to_string()))
    );
    let CompiledIterableBindings::KeyValue { key, value } = bindings else {
        panic!("expected indexed string bindings");
    };
    assert_eq!(key[0].name, "index");
    assert_eq!(value[0].name, "byte");

    let CompiledLoopKind::Iterable { bindings, .. } = &compiled.loops[5].kind else {
        panic!("expected destructuring loop");
    };
    let CompiledIterableBindings::Single(bindings) = bindings else {
        panic!("expected single destructuring pattern");
    };
    assert_eq!(
        bindings
            .iter()
            .map(|binding| binding.name.as_str())
            .collect::<Vec<_>>(),
        ["left", "right"]
    );
    assert_eq!(bindings[0].register, Some(2));
    assert_eq!(bindings[1].register, Some(3));
    assert!(bindings.iter().all(|binding| binding.fresh_per_iteration));

    let controls: Vec<_> = compiled
        .loop_controls
        .iter()
        .map(|control| (control.kind, control.target_loop))
        .collect();
    assert_eq!(controls, [(LoopControlKind::Continue, 6)]);
}
