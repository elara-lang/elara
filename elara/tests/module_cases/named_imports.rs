use elara::compiler::{
    CompiledExprKind, CompiledImportBindingKind, MemoryModuleLoader, compile_source_with_loader,
};
use elara::status::ElaraStatus;

const GEOMETRY: &str = "\
export const SCALE = 2\n\
export let base = 10\n\
export type Point = struct { x: int, y: int }\n\
export type Shape = enum { Circle(radius: int), Empty }\n\
export type Origin = Point\n\
export fn add(a: int, b: int) -> int { return a + b }\n\
export fn make_point(x: int, y: int) -> Point { return Point { x: x, y: y } }\n\
";

pub fn named_imports_bind_values_and_exported_types_and_reject_missing_exports() {
    let mut loader = MemoryModuleLoader::new();
    loader.insert_source("lib/geometry.ela", GEOMETRY);
    let source = "\
let hoisted_call = add(1, 2)\n\
import { add, SCALE, Point, Shape, Origin as BasePoint, make_point as build } from \"lib/geometry\"\n\
let result = add(1, 2)\n\
let origin: Point = Point { x: 1, y: 2 }\n\
let alias_point: BasePoint = origin\n\
let shape: Shape = Shape.Circle(3)\n\
let matched_shape = match shape { Shape.Circle(radius) => radius, Shape.Empty => 0 }\n\
let made = build(4, 5)\n\
let matched = match origin { Point { x, .. } => x }\n\
fn Point:shift(dx: int) -> Point { return Point { x: self.x + dx, y: self.y } }\n\
";
    let compiled = compile_source_with_loader(source, &mut loader).expect("named imports compile");
    assert_eq!(compiled.imports.len(), 1);
    let import = &compiled.imports[0];
    assert_eq!(import.key, "lib/geometry");
    assert_eq!(import.specifier, "lib/geometry");
    assert_eq!(import.bindings.len(), 6);
    for (index, expected_local, expected_export, expected_kind, expected_register) in [
        (0, "add", "add", CompiledImportBindingKind::Value, Some(1)),
        (
            1,
            "SCALE",
            "SCALE",
            CompiledImportBindingKind::Value,
            Some(2),
        ),
        (2, "Point", "Point", CompiledImportBindingKind::Type, None),
        (3, "Shape", "Shape", CompiledImportBindingKind::Type, None),
        (
            4,
            "BasePoint",
            "Origin",
            CompiledImportBindingKind::Type,
            None,
        ),
        (
            5,
            "build",
            "make_point",
            CompiledImportBindingKind::Value,
            Some(3),
        ),
    ] {
        let binding = &import.bindings[index];
        assert_eq!(binding.local_name, expected_local);
        assert_eq!(binding.export_name.as_deref(), Some(expected_export));
        assert_eq!(binding.kind, expected_kind);
        assert_eq!(binding.register, expected_register);
    }

    assert_eq!(compiled.binding("add").expect("add").register, Some(1));
    assert_eq!(compiled.binding("SCALE").expect("SCALE").register, Some(2));
    assert_eq!(compiled.binding("build").expect("build").register, Some(3));
    assert!(compiled.binding("Point").is_none());
    assert!(compiled.binding("Shape").is_none());
    assert!(compiled.binding("BasePoint").is_none());
    assert_eq!(
        compiled.binding("hoisted_call").expect("hoisted").register,
        Some(4)
    );
    assert_eq!(
        compiled.binding("result").expect("result").register,
        Some(5)
    );
    assert_eq!(compiled.register_count, 12);
    assert_eq!(
        compiled.calls[0].callee.kind,
        CompiledExprKind::Local {
            name: "add".to_string(),
            register: Some(1),
        }
    );
    let shift = compiled.function("shift").expect("shift method");
    assert_eq!(shift.method_type.as_deref(), Some("Point"));
    for imported_type in ["Point", "Shape", "BasePoint"] {
        assert!(
            compiled.interface.types.contains_key(imported_type),
            "imported type {imported_type} should resolve"
        );
    }

    let dependency = compile_source_with_loader(GEOMETRY, &mut MemoryModuleLoader::new())
        .expect("dependency compiles");
    let mut bytecode_loader = MemoryModuleLoader::new();
    bytecode_loader.insert_bytecode("lib/bytecode.elac", dependency.interface.clone());
    let bytecode_main = "\
import { Point as BPoint, add as badd } from \"lib/bytecode\"\n\
let p: BPoint = BPoint { x: 1, y: 2 }\n\
let total = badd(1, 2)\n\
let matched = match p { BPoint { x, .. } => x }\n\
";
    let bytecode_compiled = compile_source_with_loader(bytecode_main, &mut bytecode_loader)
        .expect("bytecode interface imports compile");
    assert_eq!(bytecode_compiled.imports[0].key, "lib/bytecode");
    assert_eq!(
        bytecode_compiled.imports[0].bindings[0].kind,
        CompiledImportBindingKind::Type
    );
    assert_eq!(
        bytecode_compiled.imports[0].bindings[0].local_name,
        "BPoint"
    );
    assert_eq!(
        bytecode_compiled.imports[0].bindings[1].kind,
        CompiledImportBindingKind::Value
    );
    assert_eq!(
        bytecode_compiled.imports[0].bindings[1]
            .export_name
            .as_deref(),
        Some("add")
    );
    assert_eq!(
        bytecode_compiled.binding("badd").expect("badd").register,
        Some(1)
    );
    assert_eq!(bytecode_compiled.binding("p").expect("p").register, Some(2));

    let mut native_loader = MemoryModuleLoader::new();
    native_loader.insert_native("host/native");
    let native_compiled = compile_source_with_loader(
        "import { anything as value } from \"host/native\"\nlet x = value\n",
        &mut native_loader,
    )
    .expect("native named import compiles");
    let native_import = &native_compiled.imports[0];
    assert_eq!(native_import.key, "host/native");
    assert_eq!(
        native_import.bindings[0].kind,
        CompiledImportBindingKind::Value
    );
    assert_eq!(
        native_import.bindings[0].export_name.as_deref(),
        Some("anything")
    );
    assert_eq!(
        native_compiled.binding("value").expect("value").register,
        Some(1)
    );

    let mut error_loader = MemoryModuleLoader::new();
    error_loader.insert_source("lib/geometry", GEOMETRY);
    for (source, status, message) in [
        (
            "import { missing } from \"lib/geometry\"\n",
            ElaraStatus::ErrModule,
            "Module 'lib/geometry' has no export 'missing'",
        ),
        (
            "import { missing } from \"lib/geometry.ela\"\n",
            ElaraStatus::ErrModule,
            "Module 'lib/geometry' has no export 'missing'",
        ),
        (
            "import \"absent/dep\"\n",
            ElaraStatus::ErrModule,
            "Module not found: 'absent/dep'",
        ),
        (
            "import \"absent/dep.ela\"\n",
            ElaraStatus::ErrModule,
            "Module not found: 'absent/dep'",
        ),
        (
            "import { add, add } from \"lib/geometry\"\n",
            ElaraStatus::ErrSyntax,
            "Duplicate import 'add'",
        ),
        (
            "import { add as v, SCALE as v } from \"lib/geometry\"\n",
            ElaraStatus::ErrSyntax,
            "Duplicate import 'v'",
        ),
        (
            "import { add as x, add as y } from \"lib/geometry\"\n",
            ElaraStatus::ErrSyntax,
            "Duplicate import 'add'",
        ),
    ] {
        let error = compile_source_with_loader(source, &mut error_loader)
            .expect_err("invalid named import must fail");
        assert_eq!(error.status, status, "source={source}");
        assert_eq!(error.message, message, "source={source}");
    }

    let mut bad_loader = MemoryModuleLoader::new();
    bad_loader.insert_source("bad/dep", "export var mutable = 1\n");
    let error = compile_source_with_loader("import \"bad/dep\" as dep\n", &mut bad_loader)
        .expect_err("dependency compile errors propagate");
    assert_eq!(error.status, ElaraStatus::ErrSyntax);
    assert_eq!(error.message, "Cannot export mutable binding 'mutable'");

    let mut cycle_loader = MemoryModuleLoader::new();
    cycle_loader.insert_source("cycle/a", "import \"cycle/b\" as b\nexport let a = 1\n");
    cycle_loader.insert_source("cycle/b", "import \"cycle/a\" as a\nexport let b = 1\n");
    let error = compile_source_with_loader("import \"cycle/a\" as a\n", &mut cycle_loader)
        .expect_err("compile-time cycle fails");
    assert_eq!(error.status, ElaraStatus::ErrModule);
    assert_eq!(
        error.message,
        "Circular module dependency detected: 'cycle/a'"
    );
}
