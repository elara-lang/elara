use crate::common::*;

use elara::ast::{AssignOp, BindingKind, TypeExprKind};
use elara::compiler::{
    CompiledExprKind, ConstValue, MemoryModuleLoader, TypeCheckBoundary, compile_source_with_loader,
};
use elara::status::ElaraStatus;

pub fn compiler_resolves_scopes_upvalues_hoisting_and_inlines_consts() {
    let source = "\
let base = 10\n\
let early = later()\n\
const K = 2 + 3 * 4\n\
const NAME = \"a\" + \"b\"\n\
let typed: Point = Point { x: K }\n\
{\n\
let base = 20\n\
let shadowed = base\n\
}\n\
let restored = base\n\
fn later() -> int { return base + K }\n\
fn outer(x: int) -> int {\n\
    const LOCAL = 2\n\
    fn inner() -> int { return x + base + LOCAL }\n\
    return inner()\n\
}\n\
fn Point:shift(dx: int) -> Point { return Point { x: self.x + dx } }\n\
type Point = struct { x: int }\n\
export fn exported(x: int) -> int { return outer(x) }\n";
    let compiled = compile_source(source).expect("front-end source compiles");

    let base = compiled.binding("base").expect("base");
    assert_eq!(base.kind, BindingKind::Let);
    assert_eq!(base.register, Some(1));
    let early = compiled.binding("early").expect("early");
    assert_eq!(early.register, Some(2));

    let constant = compiled.binding("K").expect("K");
    assert_eq!(constant.kind, BindingKind::Const);
    assert_eq!(constant.register, None);
    assert_eq!(constant.const_value, Some(ConstValue::Int(14)));
    let name = compiled.binding("NAME").expect("NAME");
    assert_eq!(name.register, None);
    assert_eq!(name.const_value, Some(ConstValue::String("ab".to_string())));

    let shadowed = compiled.binding("shadowed").expect("shadowed");
    let restored = compiled.binding("restored").expect("restored");
    assert!(shadowed.scope_depth > base.scope_depth);
    assert_eq!(shadowed.register, Some(5));
    assert_eq!(restored.register, Some(4));

    assert!(compiled.hoisted_functions.contains("later"));
    assert!(compiled.hoisted_functions.contains("outer"));
    assert!(compiled.hoisted_functions.contains("exported"));
    assert!(compiled.hoisted_types.contains("Point"));

    let later = compiled.function("later").expect("later");
    assert_eq!(later.captures.len(), 1);
    assert_eq!(later.captures[0].name, "base");
    assert_eq!(later.captures[0].register, Some(1));
    assert!(!later.captures.iter().any(|capture| capture.name == "K"));

    let outer = compiled.function("outer").expect("outer");
    let local = outer.binding("LOCAL").expect("LOCAL");
    assert_eq!(local.kind, BindingKind::Const);
    assert_eq!(local.register, None);
    assert_eq!(local.const_value, Some(ConstValue::Int(2)));
    let inner = compiled.function("inner").expect("inner");
    let captured: Vec<_> = inner
        .captures
        .iter()
        .map(|capture| (capture.name.as_str(), capture.register))
        .collect();
    assert_eq!(captured, vec![("x", Some(0)), ("base", Some(1))]);
    assert!(
        !inner
            .captures
            .iter()
            .any(|capture| capture.name == "LOCAL" || capture.name == "K")
    );

    let shift = compiled.function("shift").expect("shift method");
    assert_eq!(shift.method_type.as_deref(), Some("Point"));
    assert!(compiled.export("exported").is_some());
    let early_call = compiled
        .calls
        .iter()
        .find(|call| matches!(call.callee.kind, CompiledExprKind::Other))
        .or_else(|| compiled.calls.first());
    assert!(early_call.is_some());

    let type_error = compile_source("let x: int = \"bad\"\n").expect_err("static type mismatch");
    assert_eq!(type_error.status, ElaraStatus::ErrType);
    assert_eq!(
        type_error.message,
        "Type mismatch: expected int, got string"
    );
    assert_eq!(type_error.line, 1);
    assert!(type_error.column > 0);
    let return_error =
        compile_source("fn f() -> int { return \"bad\" }\n").expect_err("static return mismatch");
    assert_eq!(return_error.status, ElaraStatus::ErrType);
    assert_eq!(
        return_error.message,
        "Type mismatch: expected int, got string"
    );
    let method_error = compile_source("fn int:bad() {}\n").expect_err("builtin method type");
    assert_eq!(method_error.status, ElaraStatus::ErrType);
    assert_eq!(method_error.message, "int is not a struct or enum");
    let export_error = compile_source("export var mutable = 1\n").expect_err("mutable export");
    assert_eq!(export_error.status, ElaraStatus::ErrSyntax);
    assert_eq!(
        export_error.message,
        "Cannot export mutable binding 'mutable'"
    );

    let mut loader = MemoryModuleLoader::new();
    loader.insert_source(
        "lib/dep.ela",
        "export type Point = struct { x: int }\n\
export fn make(x: int) -> int { return x }\n",
    );
    let imported = compile_source_with_loader(
        "import { Point, make } from \"lib/dep\"\n\
let p: Point = Point { x: 1 }\n\
let n: int = make(2)\n",
        &mut loader,
    )
    .expect("imported interface compiles");
    assert_eq!(imported.imports.len(), 1);
    assert_eq!(imported.imports[0].key, "lib/dep");
    assert!(imported.interface.types.contains_key("Point"));
    assert_eq!(imported.binding("n").expect("n").register, Some(3));
    let imported_error = compile_source_with_loader(
        "import { Point } from \"lib/dep\"\n\
let p: Point = Point { x: \"bad\" }\n",
        &mut loader,
    )
    .expect_err("imported struct field type mismatch");
    assert_eq!(imported_error.status, ElaraStatus::ErrType);
    assert_eq!(
        imported_error.message,
        "Type mismatch: expected int, got string"
    );

    let typed_source = "\
export type Point = struct { x: int }\n\
var counter: int = 0\n\
counter = 1\n\
counter += 2\n\
let value: int = 1\n\
let (first: int, second) = (1, 2)\n\
let origin: Point = Point { x: 1 }\n\
fn work(input: int) -> int { return input }\n\
export let exported = value\n\
export const LIMIT = 5\n";
    let typed = compile_source(typed_source).expect("typed bindings compile");
    let is_named = |annotation: &elara::ast::TypeExpr, name: &str| matches!(&annotation.kind, TypeExprKind::Named(found) if found == name);
    assert!(typed.type_checks.iter().any(|check| {
        check.boundary == TypeCheckBoundary::BindingInit
            && check.register == Some(1)
            && is_named(&check.annotation, "int")
    }));
    assert_eq!(
        typed
            .type_checks
            .iter()
            .filter(|check| {
                check.boundary == TypeCheckBoundary::BindingAssign
                    && check.register == Some(1)
                    && is_named(&check.annotation, "int")
            })
            .count(),
        2
    );
    assert!(typed.type_checks.iter().any(|check| {
        check.boundary == TypeCheckBoundary::BindingInit
            && check.register == Some(2)
            && is_named(&check.annotation, "int")
    }));
    assert!(typed.type_checks.iter().any(|check| {
        check.boundary == TypeCheckBoundary::PatternBinding
            && check.register == Some(3)
            && is_named(&check.annotation, "int")
    }));
    assert!(typed.type_checks.iter().any(|check| {
        check.boundary == TypeCheckBoundary::BindingInit
            && check.register == Some(5)
            && is_named(&check.annotation, "Point")
    }));
    assert!(
        !typed
            .type_checks
            .iter()
            .any(|check| { check.register == Some(4) })
    );

    assert_eq!(typed.binding("first").expect("first").register, Some(3));
    assert_eq!(typed.binding("second").expect("second").register, Some(4));
    assert_eq!(typed.binding("origin").expect("origin").register, Some(5));
    assert_eq!(typed.assignments.len(), 2);
    for (index, expected_op) in [(0, AssignOp::Assign), (1, AssignOp::AddAssign)] {
        let assignment = &typed.assignments[index];
        assert_eq!(assignment.op, expected_op);
        assert!(!assignment.place.checks_frozen_table);
        assert!(!assignment.place.checks_array_bounds);
        assert!(matches!(
            &assignment.place.kind,
            elara::compiler::CompiledPlaceKind::Binding { name, register: Some(1) }
                if name == "counter"
        ));
    }
    assert!(matches!(
        typed.assignments[1].steps.as_slice(),
        [
            elara::compiler::AssignmentStep::ReadPlace,
            elara::compiler::AssignmentStep::EvaluateValue(_),
            elara::compiler::AssignmentStep::ApplyCompound(AssignOp::AddAssign),
            elara::compiler::AssignmentStep::WritePlace,
        ]
    ));

    let work = typed.function("work").expect("work function");
    assert_eq!(work.fixed_params, 1);
    assert!(work.type_checks.iter().any(|check| {
        check.boundary == TypeCheckBoundary::FunctionParam
            && check.register == Some(0)
            && is_named(&check.annotation, "int")
    }));
    assert!(work.type_checks.iter().any(|check| {
        check.boundary == TypeCheckBoundary::FunctionReturn
            && check.register == Some(0)
            && is_named(&check.annotation, "int")
    }));

    assert_eq!(typed.exports_register, 0);
    let epilogue = typed.epilogue.value.as_ref().expect("module epilogue");
    assert!(matches!(
        &epilogue.kind,
        CompiledExprKind::Local { name, register: Some(0) } if name == "<exports>"
    ));
    let runtime_names: Vec<_> = typed
        .runtime_exports()
        .map(|export| export.name.as_str())
        .collect();
    assert_eq!(runtime_names, ["exported", "LIMIT"]);
    assert_eq!(
        typed.export("exported").expect("exported").kind,
        elara::compiler::CompiledExportKind::Snapshot { register: Some(6) }
    );
    assert_eq!(
        typed.export("LIMIT").expect("LIMIT").kind,
        elara::compiler::CompiledExportKind::Const {
            value: ConstValue::Int(5),
        }
    );
    assert_eq!(
        typed.export("Point").expect("Point").kind,
        elara::compiler::CompiledExportKind::Type
    );
    assert!(typed.hoisted_types.contains("Point"));
}
