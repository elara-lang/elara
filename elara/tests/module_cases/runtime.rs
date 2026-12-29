use core::ffi::c_void;
use core::ptr::null_mut;
use std::cell::Cell;
use std::rc::Rc;

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{
    GcHeader, InternPool, ObjTable, TableError, Value, table_from_entries, table_set,
};
use elara::vm::{
    ELARA_CAP_ALL, ELARA_CAP_BIT, ELARA_CAP_MATH, ELARA_CAP_STRING, ELARA_CAP_TABLE,
    MODULE_LOADING_SENTINEL, MODULE_LOADING_SENTINEL_VALUE, ModuleCache, ModuleError,
    RuntimeModuleLoader, table_is_frozen,
};

use super::support::{cleanup_objects, intern_value};

pub fn importing_same_module_twice_returns_the_same_frozen_singleton() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let answer_key = intern_value(&mut pool, &mut alloc, &mut all_objects, b"answer");
    let table = table_from_entries(
        &[(answer_key, Value::from_i48(42))],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("exports table");
    let calls = Rc::new(Cell::new(0usize));
    let mut loader = {
        let calls = Rc::clone(&calls);
        move |_: &str, _: &mut ModuleCache| -> Result<Value, ModuleError> {
            calls.set(calls.get() + 1);
            Ok(table)
        }
    };
    let mut cache = ModuleCache::new(ELARA_CAP_ALL);
    let first = cache
        .load_module("lib/singleton.ela", &mut loader)
        .expect("first load");
    let second = cache
        .op_import("lib/singleton", &mut loader)
        .expect("second load");
    assert_eq!(first, second);
    assert_eq!(first.as_obj(), second.as_obj());
    assert_eq!(calls.get(), 1);
    assert_eq!(cache.cached("lib/singleton.ela"), Some(first));
    assert!(cache.is_frozen("lib/singleton"));
    assert!(table_is_frozen(first));
    assert_ne!(
        // SAFETY: `first` was verified as a table and points to a live table.
        unsafe { (*first.as_obj().cast::<ObjTable>()).flags },
        0
    );

    let mut invoke = |_: Value, _: &[Value]| -> Result<Value, TableError> {
        panic!("unexpected metamethod invocation")
    };
    let error = table_set(
        first,
        answer_key,
        Value::from_i48(99),
        &mut alloc,
        &mut invoke,
    )
    .expect_err("frozen exports reject mutation");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "Cannot modify frozen table");
    let answer = cache
        .import_name("lib/singleton", "answer", &mut loader)
        .expect("named export");
    assert_eq!(answer, Value::from_i48(42));
    assert_eq!(calls.get(), 1);
    let error = cache
        .import_name("lib/singleton", "missing", &mut loader)
        .expect_err("missing export");
    assert_eq!(error.status, ElaraStatus::ErrModule);
    assert_eq!(
        error.message,
        "Module 'lib/singleton' has no export 'missing'"
    );

    let mut bad_loader =
        |_: &str, _: &mut ModuleCache| -> Result<Value, ModuleError> { Ok(Value::from_i48(1)) };
    let error = cache
        .load_module("bad/module", &mut bad_loader)
        .expect_err("non-table export");
    assert_eq!(error.status, ElaraStatus::ErrModule);
    assert_eq!(error.message, "Module did not return an exports table");
    assert!(cache.cached("bad/module").is_none());

    let mut missing_loader = |key: &str, _: &mut ModuleCache| -> Result<Value, ModuleError> {
        Err(ModuleError::not_found(key))
    };
    let error = cache
        .load_module("missing/mod.ela", &mut missing_loader)
        .expect_err("missing module");
    assert_eq!(error.status, ElaraStatus::ErrModule);
    assert_eq!(error.message, "Module not found: 'missing/mod'");
    assert!(cache.cached("missing/mod").is_none());

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}

struct CycleLoader {
    a: Value,
    b: Value,
}

impl RuntimeModuleLoader for CycleLoader {
    fn load(&mut self, key: &str, cache: &mut ModuleCache) -> Result<Value, ModuleError> {
        match key {
            "cycle/a" => {
                let _ = cache.load_module("cycle/b", self)?;
                Ok(self.a)
            }
            "cycle/b" => {
                let _ = cache.load_module("cycle/a.ela", self)?;
                Ok(self.b)
            }
            _ => Err(ModuleError::not_found(key)),
        }
    }
}

pub fn circular_import_cycle_fails_with_exact_err_module_message() {
    assert_eq!(MODULE_LOADING_SENTINEL, 0x7FFF_0000_0000_0001);
    assert_eq!(MODULE_LOADING_SENTINEL_VALUE.0, MODULE_LOADING_SENTINEL);
    assert!(MODULE_LOADING_SENTINEL_VALUE.is_lightud());
    assert_eq!(
        MODULE_LOADING_SENTINEL_VALUE.as_lightud(),
        std::ptr::dangling_mut::<c_void>()
    );

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let a = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("a table");
    let b = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("b table");
    let mut loader = CycleLoader { a, b };
    let mut cache = ModuleCache::new(ELARA_CAP_ALL);
    let error = cache
        .load_module("cycle/a.ela", &mut loader)
        .expect_err("cycle fails");
    assert_eq!(error.status, ElaraStatus::ErrModule);
    assert_eq!(
        error.message,
        "Circular module dependency detected: 'cycle/a'"
    );
    assert!(cache.cached("cycle/a").is_none());
    assert!(cache.cached("cycle/b").is_none());

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}

pub fn intrinsic_modules_win_over_files_and_capability_errors_are_exact() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let sin_key = intern_value(&mut pool, &mut alloc, &mut all_objects, b"sin");
    let math_table = table_from_entries(
        &[(sin_key, Value::from_i48(7))],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("math table");
    let file_table = table_from_entries(
        &[(sin_key, Value::from_i48(99))],
        &mut alloc,
        &mut all_objects,
        0,
    )
    .expect("file table");
    let string_table =
        table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("string table");
    let array_table =
        table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("array table");
    let table_table =
        table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("table table");
    let bit_table = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("bit table");
    let fiber_table =
        table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("fiber table");
    let gc_table = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("gc table");
    let sys_table = table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("sys table");

    let calls = Rc::new(Cell::new(0usize));
    let mut file_loader = {
        let calls = Rc::clone(&calls);
        move |_: &str, _: &mut ModuleCache| -> Result<Value, ModuleError> {
            calls.set(calls.get() + 1);
            Ok(file_table)
        }
    };

    let mut disabled = ModuleCache::new(0);
    disabled
        .register_intrinsic("math", math_table)
        .expect("register math");
    disabled
        .register_intrinsic("fiber", fiber_table)
        .expect("register fiber");
    disabled
        .register_intrinsic("gc", gc_table)
        .expect("register gc");
    disabled
        .register_intrinsic("sys", sys_table)
        .expect("register sys");
    for key in ["math", "string", "array", "table", "bit"] {
        let error = disabled
            .load_module(key, &mut file_loader)
            .expect_err("disabled intrinsic");
        assert_eq!(error.status, ElaraStatus::ErrModule, "key={key}");
        assert_eq!(
            error.message,
            format!("Module '{key}' is disabled by sandbox capabilities"),
            "key={key}"
        );
    }
    let error = disabled
        .load_module("math.ela", &mut file_loader)
        .expect_err("disabled normalized intrinsic");
    assert_eq!(
        error.message,
        "Module 'math' is disabled by sandbox capabilities"
    );
    for (key, expected) in [("fiber", fiber_table), ("gc", gc_table), ("sys", sys_table)] {
        let exports = disabled
            .op_import(key, &mut file_loader)
            .expect("always-available intrinsic");
        assert_eq!(exports, expected);
        assert!(table_is_frozen(exports));
    }
    assert_eq!(calls.get(), 0);

    let mut math_caps = ModuleCache::new(ELARA_CAP_MATH);
    math_caps
        .register_intrinsic("math", math_table)
        .expect("register math");
    math_caps
        .register_intrinsic("string", string_table)
        .expect("register string");
    let exports = math_caps
        .load_module("math.ela", &mut file_loader)
        .expect("math enabled");
    assert_eq!(exports, math_table);
    let error = math_caps
        .load_module("string", &mut file_loader)
        .expect_err("string disabled");
    assert_eq!(
        error.message,
        "Module 'string' is disabled by sandbox capabilities"
    );
    assert_eq!(
        math_caps
            .import_name("math", "sin", &mut file_loader)
            .expect("intrinsic export"),
        Value::from_i48(7)
    );

    let mut string_caps = ModuleCache::new(ELARA_CAP_STRING);
    string_caps
        .register_intrinsic("string", string_table)
        .expect("register string");
    assert_eq!(
        string_caps
            .load_module("string", &mut file_loader)
            .expect("string enabled"),
        string_table
    );

    let mut table_caps = ModuleCache::new(ELARA_CAP_TABLE);
    table_caps
        .register_intrinsic("array", array_table)
        .expect("register array");
    table_caps
        .register_intrinsic("table", table_table)
        .expect("register table");
    assert_eq!(
        table_caps
            .load_module("array", &mut file_loader)
            .expect("array enabled"),
        array_table
    );
    assert_eq!(
        table_caps
            .load_module("table", &mut file_loader)
            .expect("table enabled"),
        table_table
    );
    assert_eq!(
        table_caps
            .load_module("bit", &mut file_loader)
            .expect_err("bit disabled")
            .message,
        "Module 'bit' is disabled by sandbox capabilities"
    );

    let mut bit_caps = ModuleCache::new(ELARA_CAP_BIT);
    bit_caps
        .register_intrinsic("bit", bit_table)
        .expect("register bit");
    assert_eq!(
        bit_caps
            .load_module("bit", &mut file_loader)
            .expect("bit enabled"),
        bit_table
    );

    let mut all_caps = ModuleCache::new(ELARA_CAP_ALL);
    all_caps
        .register_intrinsic("math", math_table)
        .expect("register math");
    let exports = all_caps
        .load_module("math", &mut file_loader)
        .expect("intrinsic wins over files");
    assert_eq!(exports, math_table);
    assert_eq!(calls.get(), 0);
    assert!(table_is_frozen(exports));
    assert_eq!(
        all_caps
            .import_name("math.ela", "sin", &mut file_loader)
            .expect("math sin"),
        Value::from_i48(7)
    );
    assert_eq!(calls.get(), 0);

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
