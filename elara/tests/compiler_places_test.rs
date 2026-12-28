mod common;

use core::ptr::{NonNull, null_mut};

use common::parse_ok;
use elara::ast::AssignOp;
use elara::compiler::{
    AssignmentStep, CompiledExprKind, CompiledPlaceKind, PlaceError, check_array_write_index,
    check_table_write_target, compile_module,
};
use elara::status::ElaraStatus;
use elara::value::{GcHeader, ObjArray, ObjTable, ObjType, TABLE_FLAG_FROZEN, Value};

fn compile_source(
    source: &str,
) -> Result<elara::compiler::CompiledModule, elara::compiler::CompileError> {
    let module = parse_ok(source);
    compile_module(&module)
}

fn assert_runtime_place_error(result: Result<(), PlaceError>, message: &str) {
    let error = result.expect_err("expected place error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

#[test]
fn compound_assignment_evaluates_place_expressions_exactly_once() {
    let source = "\
var array = [10, 20]\n\
var table = { value: 1 }\n\
var count = 0\n\
fn bump() -> int { return 1 }\n\
array[bump()] += bump()\n\
table[bump()] = bump()\n\
table.value += 2\n\
count += 1\n";
    let module = compile_source(source).expect("assignments compile");
    assert_eq!(module.assignments.len(), 4);

    let index_compound = &module.assignments[0];
    assert_eq!(index_compound.op, AssignOp::AddAssign);
    let CompiledPlaceKind::Index { object, index } = &index_compound.place.kind else {
        panic!("expected index place");
    };
    assert!(index_compound.place.checks_frozen_table);
    assert!(index_compound.place.checks_array_bounds);
    assert_eq!(
        object.kind,
        CompiledExprKind::Local {
            name: "array".to_string(),
            register: Some(1)
        }
    );
    assert_eq!(index.kind, CompiledExprKind::Call);
    match index_compound.steps.as_slice() {
        [
            AssignmentStep::EvaluateBase(base_step),
            AssignmentStep::EvaluateIndex(index_step),
            AssignmentStep::ReadPlace,
            AssignmentStep::EvaluateValue(value_step),
            AssignmentStep::ApplyCompound(op),
            AssignmentStep::CheckFrozenTable,
            AssignmentStep::CheckArrayBounds,
            AssignmentStep::WritePlace,
        ] => {
            assert_eq!(base_step.span, object.span);
            assert_eq!(index_step.span, index.span);
            assert_eq!(value_step.span, index_compound.value.span);
            assert_eq!(value_step.kind, CompiledExprKind::Call);
            assert_ne!(index_step.span, value_step.span);
            assert_eq!(*op, AssignOp::AddAssign);
        }
        steps => panic!("unexpected compound index steps: {steps:?}"),
    }
    assert_eq!(
        index_compound
            .steps
            .iter()
            .filter(|step| matches!(step, AssignmentStep::EvaluateBase(_)))
            .count(),
        1
    );
    assert_eq!(
        index_compound
            .steps
            .iter()
            .filter(|step| matches!(step, AssignmentStep::EvaluateIndex(_)))
            .count(),
        1
    );
    assert_eq!(
        index_compound
            .steps
            .iter()
            .filter(|step| matches!(step, AssignmentStep::EvaluateValue(_)))
            .count(),
        1
    );

    let index_plain = &module.assignments[1];
    assert_eq!(index_plain.op, AssignOp::Assign);
    let CompiledPlaceKind::Index { object, index } = &index_plain.place.kind else {
        panic!("expected index place");
    };
    assert_eq!(
        object.kind,
        CompiledExprKind::Local {
            name: "table".to_string(),
            register: Some(2)
        }
    );
    assert_eq!(index.kind, CompiledExprKind::Call);
    match index_plain.steps.as_slice() {
        [
            AssignmentStep::EvaluateBase(base_step),
            AssignmentStep::EvaluateIndex(index_step),
            AssignmentStep::EvaluateValue(value_step),
            AssignmentStep::CheckFrozenTable,
            AssignmentStep::CheckArrayBounds,
            AssignmentStep::WritePlace,
        ] => {
            assert_eq!(base_step.span, object.span);
            assert_eq!(index_step.span, index.span);
            assert_eq!(value_step.span, index_plain.value.span);
            assert_eq!(value_step.kind, CompiledExprKind::Call);
            assert_ne!(index_step.span, value_step.span);
        }
        steps => panic!("unexpected plain index steps: {steps:?}"),
    }

    let field_compound = &module.assignments[2];
    assert_eq!(field_compound.op, AssignOp::AddAssign);
    let CompiledPlaceKind::Field { object, name } = &field_compound.place.kind else {
        panic!("expected field place");
    };
    assert_eq!(name, "value");
    assert_eq!(
        object.kind,
        CompiledExprKind::Local {
            name: "table".to_string(),
            register: Some(2)
        }
    );
    assert!(field_compound.place.checks_frozen_table);
    assert!(!field_compound.place.checks_array_bounds);
    match field_compound.steps.as_slice() {
        [
            AssignmentStep::EvaluateBase(base_step),
            AssignmentStep::ReadPlace,
            AssignmentStep::EvaluateValue(_),
            AssignmentStep::ApplyCompound(AssignOp::AddAssign),
            AssignmentStep::CheckFrozenTable,
            AssignmentStep::WritePlace,
        ] => assert_eq!(base_step.span, object.span),
        steps => panic!("unexpected field compound steps: {steps:?}"),
    }

    let local_compound = &module.assignments[3];
    assert!(matches!(
        local_compound.place.kind,
        CompiledPlaceKind::Binding {
            ref name,
            register: Some(3)
        } if name == "count"
    ));
    assert!(!local_compound.place.checks_frozen_table);
    assert!(!local_compound.place.checks_array_bounds);
    assert!(matches!(
        local_compound.steps.as_slice(),
        [
            AssignmentStep::ReadPlace,
            AssignmentStep::EvaluateValue(_),
            AssignmentStep::ApplyCompound(AssignOp::AddAssign),
            AssignmentStep::WritePlace,
        ]
    ));
}

#[test]
fn scopes_shadowing_and_place_checks_are_enforced() {
    let source = "\
let x = 1\n\
{\n\
let x = 2\n\
var y = x\n\
}\n\
{\n\
let z = 3\n\
}\n\
let w = x\n";
    let module = compile_source(source).expect("scopes compile");
    let xs: Vec<_> = module
        .bindings
        .iter()
        .filter(|binding| binding.name == "x")
        .collect();
    assert_eq!(xs.len(), 2);
    assert_eq!(xs[0].register, Some(1));
    assert!(xs[1].scope_depth > xs[0].scope_depth);
    let inner_y = module.binding("y").expect("y");
    assert_eq!(inner_y.scope_depth, xs[1].scope_depth);
    assert_eq!(xs[1].register, Some(2));
    assert_eq!(inner_y.register, Some(3));
    assert_eq!(module.binding("z").expect("z").register, Some(2));
    assert_eq!(module.binding("w").expect("w").register, Some(2));

    for source in ["missing[0] = 1\n", "missing.value = 1\n"] {
        let error = compile_source(source).expect_err("undeclared place must fail");
        assert_eq!(error.status, ElaraStatus::ErrSyntax);
        assert_eq!(error.message, "Undeclared identifier 'missing'");
    }
    assert!(compile_source("let xs = [1, 2]\nxs[0] = 3\n").is_ok());

    let mut frozen_table = ObjTable {
        header: GcHeader::new(ObjType::Table, 0),
        entries: null_mut(),
        metatable: null_mut(),
        gclist: null_mut(),
        count: 0,
        mask: 0,
        version: 0,
        flags: TABLE_FLAG_FROZEN,
        reserved: [0; 8],
    };
    let frozen_value = Value::from_obj(
        NonNull::new(&raw mut frozen_table.header).expect("non-null"),
        ObjType::Table,
    );
    assert_runtime_place_error(
        check_table_write_target(frozen_value),
        "Cannot modify frozen table",
    );

    let mut open_table = ObjTable {
        header: GcHeader::new(ObjType::Table, 0),
        entries: null_mut(),
        metatable: null_mut(),
        gclist: null_mut(),
        count: 0,
        mask: 0,
        version: 0,
        flags: 0,
        reserved: [0; 8],
    };
    let open_value = Value::from_obj(
        NonNull::new(&raw mut open_table.header).expect("non-null"),
        ObjType::Table,
    );
    assert!(check_table_write_target(open_value).is_ok());
    assert!(check_table_write_target(Value::from_i48(1)).is_ok());

    let mut array = ObjArray {
        header: GcHeader::new(ObjType::Array, 0),
        data: null_mut(),
        len: 2,
        capacity: 2,
        version: 0,
        reserved: 0,
    };
    let array_value = Value::from_obj(
        NonNull::new(&raw mut array.header).expect("non-null"),
        ObjType::Array,
    );
    assert_eq!(
        check_array_write_index(array_value, Value::from_i48(0)).expect("valid index"),
        Some(0)
    );
    assert_eq!(
        check_array_write_index(array_value, Value::from_i48(2)).expect("append index"),
        Some(2)
    );
    assert_eq!(
        check_array_write_index(array_value, Value::from_i48(-1)).expect("negative index"),
        Some(1)
    );
    for index in [3, -3] {
        let error = check_array_write_index(array_value, Value::from_i48(index))
            .expect_err("out of bounds");
        assert_eq!(error.status, ElaraStatus::ErrRuntime);
        assert_eq!(error.message, "Array index out of bounds");
    }
    assert_runtime_place_error(
        check_array_write_index(array_value, Value::NIL).map(|_| ()),
        "Array index must be an int, got nil",
    );

    let mut string_header = GcHeader::new(ObjType::String, 0);
    let string_value = Value::from_obj(
        NonNull::new(&raw mut string_header).expect("non-null"),
        ObjType::String,
    );
    assert_runtime_place_error(
        check_array_write_index(array_value, string_value).map(|_| ()),
        "Array index must be an int, got string",
    );
    assert_eq!(
        check_array_write_index(Value::from_i48(1), Value::from_i48(0)).expect("not an array"),
        None
    );
}
