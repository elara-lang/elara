use core::ptr::null_mut;
use std::collections::BTreeMap;

use crate::common::compile_source;

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{GcHeader, InternPool, table_from_entries};
use elara::vm::{
    ELARA_CAP_ALL, ELARA_CAP_MATH, ModuleCache, PreludeBinding, PreludeEntryKind, PreludeRegistry,
};

use super::support::cleanup_objects;

pub(super) fn check_prelude_registry() {
    let registry = PreludeRegistry::new();
    assert_eq!(
        registry.names().collect::<Vec<_>>(),
        elara::vm::PRELUDE_NAMES
    );

    let mut available_source = String::new();
    for (index, entry) in registry.entries().enumerate() {
        if entry.kind == PreludeEntryKind::SpecialForm {
            continue;
        }
        available_source.push_str(&format!("let prelude_{index} = {}\n", entry.name));
    }
    let available =
        compile_source(&available_source).expect("all prelude names are exposed in modules");
    for (index, entry) in registry.entries().enumerate() {
        if entry.kind == PreludeEntryKind::SpecialForm {
            continue;
        }
        assert!(
            available.binding(&format!("prelude_{index}")).is_some(),
            "missing prelude name {}",
            entry.name
        );
    }

    let mut shadow_source = String::new();
    for (index, entry) in registry.entries().enumerate() {
        if entry.kind == PreludeEntryKind::SpecialForm {
            continue;
        }
        shadow_source.push_str(&format!("let {} = {index}\n", entry.name));
    }
    let shadowed =
        compile_source(&shadow_source).expect("all non-special prelude names are shadowable");
    for entry in registry.entries() {
        if entry.kind == PreludeEntryKind::SpecialForm {
            continue;
        }
        assert!(
            shadowed.binding(entry.name).is_some(),
            "prelude name {} was not shadowable",
            entry.name
        );
    }
    let pcall_shadow =
        compile_source("let pcall = 1\nlet value = pcall\n").expect("pcall is shadowable");
    assert!(pcall_shadow.binding("pcall").is_some());
    assert!(pcall_shadow.binding("value").is_some());

    for source in [
        "let f = pcall\n",
        "fn f() -> any { return pcall }\n",
        "fn f() { pcall = 1 }\n",
    ] {
        let error = compile_source(source).expect_err("pcall as value must fail");
        assert_eq!(error.status, ElaraStatus::ErrSyntax, "source={source}");
        assert_eq!(
            error.message, "pcall is a compiler intrinsic and cannot be used as a value",
            "source={source}"
        );
    }

    for (name, valid_counts) in [
        ("print", vec![0usize, 1, 4]),
        ("type", vec![1]),
        ("tostring", vec![1]),
        ("tonumber", vec![1, 2]),
        ("int", vec![1]),
        ("float", vec![1]),
        ("bool", vec![1]),
        ("assert", vec![1, 2]),
        ("panic", vec![1]),
        ("pcall", vec![1, 2, 5]),
    ] {
        for count in valid_counts {
            assert!(
                registry.check_arity(name, count).is_ok(),
                "name={name} count={count}"
            );
        }
    }
    for (name, count, message) in [
        ("type", 0, "type expects 1 argument"),
        ("type", 2, "type expects 1 argument"),
        ("tostring", 0, "tostring expects 1 argument"),
        ("tonumber", 0, "tonumber expects 1 or 2 arguments"),
        ("tonumber", 3, "tonumber expects 1 or 2 arguments"),
        ("int", 0, "int expects 1 argument"),
        ("float", 2, "float expects 1 argument"),
        ("bool", 0, "bool expects 1 argument"),
        ("assert", 0, "assert expects 1 or 2 arguments"),
        ("assert", 3, "assert expects 1 or 2 arguments"),
        ("panic", 0, "panic expects 1 argument"),
        ("panic", 2, "panic expects 1 argument"),
        ("pcall", 0, "pcall expects at least 1 argument"),
    ] {
        let error = registry
            .check_arity(name, count)
            .expect_err("invalid prelude arity");
        assert_eq!(error.status, ElaraStatus::ErrRuntime, "name={name}");
        assert_eq!(error.message, message, "name={name}");
    }

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let names = [
        "math", "string", "array", "table", "bit", "sys", "fiber", "gc",
    ];
    let mut tables = BTreeMap::new();
    for name in names {
        let table = table_from_entries(&[], &mut alloc, &mut all_objects, 0)
            .expect("intrinsic exports table");
        tables.insert(name, table);
    }

    let mut cache = ModuleCache::new(ELARA_CAP_ALL);
    for (name, table) in &tables {
        cache
            .register_intrinsic(*name, *table)
            .expect("register intrinsic");
    }
    for (name, table) in &tables {
        assert_eq!(
            registry
                .resolve_binding(name, &mut cache)
                .expect("resolve intrinsic prelude binding"),
            Some(PreludeBinding::IntrinsicModule(*table)),
            "intrinsic={name}"
        );
    }
    assert_eq!(
        registry
            .resolve_binding("print", &mut cache)
            .expect("print"),
        Some(PreludeBinding::Function("print"))
    );
    assert_eq!(
        registry
            .resolve_binding("pcall", &mut cache)
            .expect("pcall"),
        Some(PreludeBinding::SpecialForm("pcall"))
    );
    assert_eq!(
        registry
            .resolve_binding("missing", &mut cache)
            .expect("unknown name"),
        None
    );

    let mut disabled = ModuleCache::new(0);
    for (name, table) in &tables {
        disabled
            .register_intrinsic(*name, *table)
            .expect("register intrinsic");
    }
    for name in ["math", "string", "array", "table", "bit"] {
        let error = registry
            .resolve_binding(name, &mut disabled)
            .expect_err("disabled intrinsic prelude binding");
        assert_eq!(error.status, ElaraStatus::ErrModule, "name={name}");
        assert_eq!(
            error.message,
            format!("Module '{name}' is disabled by sandbox capabilities"),
            "name={name}"
        );
    }
    for name in ["sys", "fiber", "gc"] {
        assert_eq!(
            registry
                .resolve_binding(name, &mut disabled)
                .expect("always-available intrinsic"),
            Some(PreludeBinding::IntrinsicModule(tables[name])),
            "name={name}"
        );
    }

    let mut math_caps = ModuleCache::new(ELARA_CAP_MATH);
    math_caps
        .register_intrinsic("math", tables["math"])
        .expect("register math");
    math_caps
        .register_intrinsic("string", tables["string"])
        .expect("register string");
    assert_eq!(
        registry
            .resolve_binding("math", &mut math_caps)
            .expect("math enabled"),
        Some(PreludeBinding::IntrinsicModule(tables["math"]))
    );
    let error = registry
        .resolve_binding("string", &mut math_caps)
        .expect_err("string disabled");
    assert_eq!(
        error.message,
        "Module 'string' is disabled by sandbox capabilities"
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
