use crate::common::*;

use elara::compiler::{CompiledExportKind, CompiledExprKind, ConstValue, MODULE_EXPORTS_REGISTER};
use elara::status::ElaraStatus;

pub fn module_exports_values_and_types_while_private_locals_stay_isolated() {
    let source = "\
let uses_later = later()\n\
let origin: Point = Point { x: 1, y: 2 }\n\
let base = 7\n\
var counter = 1\n\
const LIMIT = 10\n\
export let public_value = 3\n\
export const PUBLIC_LIMIT = 20\n\
export type Point = struct { x: int, y: int }\n\
export fn add(a: int, b: int) -> int { return a + b }\n\
fn later() -> int { return base }\n\
export { base }\n\
";
    let compiled = compile_source(source).expect("module chunk compiles");
    assert_eq!(compiled.exports_register, MODULE_EXPORTS_REGISTER);
    assert_eq!(compiled.exports_register, 0);
    let epilogue_value = compiled
        .epilogue
        .value
        .as_ref()
        .expect("module epilogue returns exports");
    assert_eq!(
        epilogue_value.kind,
        CompiledExprKind::Local {
            name: "<exports>".to_string(),
            register: Some(0),
        }
    );
    assert!(compiled.epilogue.defer_order.is_empty());
    assert!(!compiled.epilogue.direct_call);
    assert!(!compiled.epilogue.tail_call);
    assert!(compiled.hoisted_functions.contains("later"));
    assert!(compiled.hoisted_functions.contains("add"));
    assert!(compiled.hoisted_types.contains("Point"));

    let uses_later = compiled.binding("uses_later").expect("uses_later");
    assert_eq!(uses_later.register, Some(1));
    assert_eq!(uses_later.scope_depth, 2);
    let origin = compiled.binding("origin").expect("origin");
    assert_eq!(origin.register, Some(2));
    let base = compiled.binding("base").expect("base");
    assert_eq!(base.register, Some(3));
    let counter = compiled.binding("counter").expect("counter");
    assert_eq!(counter.register, Some(4));
    assert!(counter.mutable);
    let limit = compiled.binding("LIMIT").expect("LIMIT");
    assert_eq!(limit.register, None);
    assert_eq!(limit.const_value, Some(ConstValue::Int(10)));
    let public_value = compiled.binding("public_value").expect("public_value");
    assert_eq!(public_value.register, Some(5));
    assert_eq!(compiled.register_count, 6);

    let later = compiled.function("later").expect("later function");
    assert_eq!(later.captures.len(), 1);
    assert_eq!(later.captures[0].name, "base");
    assert_eq!(later.captures[0].register, Some(3));
    assert!(!later.captures[0].mutable);
    let add = compiled.function("add").expect("add function");
    assert_eq!(add.fixed_params, 2);

    assert_eq!(
        compiled
            .export("public_value")
            .expect("public_value export")
            .kind,
        CompiledExportKind::Snapshot { register: Some(5) }
    );
    assert_eq!(
        compiled.export("base").expect("base export").kind,
        CompiledExportKind::Snapshot { register: Some(3) }
    );
    assert_eq!(
        compiled
            .export("PUBLIC_LIMIT")
            .expect("PUBLIC_LIMIT export")
            .kind,
        CompiledExportKind::Const {
            value: ConstValue::Int(20),
        }
    );
    assert_eq!(
        compiled.export("add").expect("add export").kind,
        CompiledExportKind::Function
    );
    let point_export = compiled.export("Point").expect("Point export");
    assert_eq!(point_export.kind, CompiledExportKind::Type);
    assert!(!point_export.inserts_runtime_value());
    for private in ["uses_later", "origin", "counter", "LIMIT", "later"] {
        assert!(
            compiled.export(private).is_none(),
            "private binding {private} must not be exported"
        );
    }
    let runtime_names: Vec<_> = compiled
        .runtime_exports()
        .map(|export| export.name.as_str())
        .collect();
    assert_eq!(
        runtime_names,
        ["public_value", "PUBLIC_LIMIT", "add", "base"]
    );

    for (source, status, message) in [
        (
            "export var mutable = 1\n",
            ElaraStatus::ErrSyntax,
            "Cannot export mutable binding 'mutable'",
        ),
        (
            "var mutable = 1\nexport { mutable }\n",
            ElaraStatus::ErrSyntax,
            "Cannot export mutable binding 'mutable'",
        ),
        (
            "export { missing }\n",
            ElaraStatus::ErrType,
            "Unknown binding 'missing'",
        ),
        (
            "export { print }\n",
            ElaraStatus::ErrType,
            "Unknown binding 'print'",
        ),
        (
            "type T = int\nexport { T }\n",
            ElaraStatus::ErrSyntax,
            "Cannot export type 'T' in a name list; use 'export type'",
        ),
        (
            "let value = 1\nexport { value }\nexport { value }\n",
            ElaraStatus::ErrType,
            "Duplicate export 'value'",
        ),
        (
            "export fn f() {}\nexport { f }\n",
            ElaraStatus::ErrType,
            "Duplicate export 'f'",
        ),
        (
            "export let T = 1\nexport type T = int\n",
            ElaraStatus::ErrType,
            "Duplicate export 'T'",
        ),
    ] {
        let error = compile_source(source).expect_err("invalid export must fail");
        assert_eq!(error.status, status, "source={source}");
        assert_eq!(error.message, message, "source={source}");
    }

    let imported =
        compile_source("import \"math\" as m\nlet x = 1\n").expect("top-level import compiles");
    assert_eq!(imported.binding("m").expect("m").register, Some(1));
    assert_eq!(imported.binding("x").expect("x").register, Some(2));
    assert_eq!(imported.imports.len(), 1);
    assert_eq!(imported.imports[0].key, "math");

    for source in [
        "fn inner() {\n    import \"math\" as m\n}\n",
        "if true {\n    import { sin } from \"math\"\n}\n",
        "{\n    import \"math\"\n}\n",
    ] {
        let error = compile_source(source).expect_err("nested import must fail");
        assert_eq!(error.status, ElaraStatus::ErrSyntax, "source={source}");
        assert_eq!(
            error.message, "import is only allowed at module top level",
            "source={source}"
        );
    }

    for source in [
        "fn inner() {\n    export let x = 1\n}\n",
        "if true {\n    export fn f() {}\n}\n",
        "{\n    export { x }\n}\n",
        "export fn outer() {\n    export type T = int\n}\n",
    ] {
        let error = compile_source(source).expect_err("nested export must fail");
        assert_eq!(error.status, ElaraStatus::ErrSyntax, "source={source}");
        assert_eq!(
            error.message, "export is only allowed at module top level",
            "source={source}"
        );
    }

    for source in ["return\n", "return 1\n", "if true { return }\n"] {
        let error = compile_source(source).expect_err("top-level return must fail");
        assert_eq!(error.status, ElaraStatus::ErrSyntax, "source={source}");
        assert_eq!(error.message, "return outside function", "source={source}");
    }
}
