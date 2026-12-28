mod common;

use common::parse_ok;
use elara::compiler::{
    CompiledExprKind, CompiledLoopKind, ConstValue, LoopControlKind, RangeError, RangeIterator,
    RangeNumber, compile_module,
};
use elara::status::ElaraStatus;
use elara::value::Value;

fn compile_source(
    source: &str,
) -> Result<elara::compiler::CompiledModule, elara::compiler::CompileError> {
    let module = parse_ok(source);
    compile_module(&module)
}

fn collect_range(iterator: RangeIterator) -> Vec<RangeNumber> {
    iterator.collect()
}

fn assert_range_error(result: Result<RangeIterator, RangeError>, message: &str) {
    let error = result.expect_err("expected range error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

#[test]
fn for_ranges_handle_positive_negative_float_steps_and_per_iteration_closure_capture() {
    let source = "\
var sink = 0\n\
const STEP = 2\n\
for i in 0..5 {\n\
    let capture = fn() { return i }\n\
    sink += i\n\
}\n\
for i in 0..=3 {\n\
    sink += i\n\
}\n\
for i in 10..0:-2 {\n\
    sink += i\n\
}\n\
for i in 0.0..2.0:0.5 {\n\
    sink += 1\n\
}\n\
for i in 0..5 {\n\
    if i == 2 {\n\
        break\n\
    }\n\
    continue\n\
}\n\
fn bound() -> int { return 2 }\n\
for i in bound()..bound():STEP {\n\
}\n";
    let compiled = compile_source(source).expect("range loops compile");
    assert_eq!(compiled.loops.len(), 6);

    let first = &compiled.loops[0];
    let CompiledLoopKind::Range {
        start,
        end,
        step,
        inclusive,
        binding,
    } = &first.kind
    else {
        panic!("expected range loop");
    };
    assert!(!inclusive);
    assert_eq!(start.kind, CompiledExprKind::Literal(ConstValue::Int(0)));
    assert_eq!(end.kind, CompiledExprKind::Literal(ConstValue::Int(5)));
    assert!(step.is_none());
    assert_eq!(binding.name, "i");
    assert_eq!(binding.register, Some(2));
    assert!(!binding.mutable);
    assert!(binding.fresh_per_iteration);

    let inclusive_loop = &compiled.loops[1];
    let CompiledLoopKind::Range {
        start,
        end,
        inclusive,
        ..
    } = &inclusive_loop.kind
    else {
        panic!("expected inclusive range loop");
    };
    assert!(*inclusive);
    assert_eq!(start.kind, CompiledExprKind::Literal(ConstValue::Int(0)));
    assert_eq!(end.kind, CompiledExprKind::Literal(ConstValue::Int(3)));

    let negative = &compiled.loops[2];
    let CompiledLoopKind::Range {
        start,
        end,
        step,
        inclusive,
        ..
    } = &negative.kind
    else {
        panic!("expected negative-step range loop");
    };
    assert!(!inclusive);
    assert_eq!(start.kind, CompiledExprKind::Literal(ConstValue::Int(10)));
    assert_eq!(end.kind, CompiledExprKind::Literal(ConstValue::Int(0)));
    assert!(step.is_some());

    let float_loop = &compiled.loops[3];
    let CompiledLoopKind::Range {
        start,
        end,
        step,
        inclusive,
        ..
    } = &float_loop.kind
    else {
        panic!("expected float range loop");
    };
    assert!(!inclusive);
    assert_eq!(
        start.kind,
        CompiledExprKind::Literal(ConstValue::Float(0.0))
    );
    assert_eq!(end.kind, CompiledExprKind::Literal(ConstValue::Float(2.0)));
    let Some(step) = step else {
        panic!("expected explicit float step");
    };
    assert_eq!(step.kind, CompiledExprKind::Literal(ConstValue::Float(0.5)));

    let break_loop = &compiled.loops[4];
    assert_eq!(break_loop.id, 4);
    let controls: Vec<_> = compiled
        .loop_controls
        .iter()
        .map(|control| (control.kind, control.target_loop))
        .collect();
    assert_eq!(
        controls,
        [(LoopControlKind::Break, 4), (LoopControlKind::Continue, 4),]
    );

    let evaluated_once = &compiled.loops[5];
    let CompiledLoopKind::Range {
        start, end, step, ..
    } = &evaluated_once.kind
    else {
        panic!("expected evaluated-once range loop");
    };
    assert_eq!(start.kind, CompiledExprKind::Call);
    assert_eq!(end.kind, CompiledExprKind::Call);
    let Some(step) = step else {
        panic!("expected step expression");
    };
    assert_eq!(step.kind, CompiledExprKind::Const(ConstValue::Int(2)));
    assert_ne!(start.span, end.span);
    assert_ne!(end.span, step.span);
    assert_ne!(start.span, step.span);

    let positive_exclusive =
        RangeIterator::new(Value::from_i48(0), Value::from_i48(4), None, false)
            .expect("positive range");
    assert!(!positive_exclusive.is_float());
    assert_eq!(
        collect_range(positive_exclusive),
        vec![
            RangeNumber::Int(0),
            RangeNumber::Int(1),
            RangeNumber::Int(2),
            RangeNumber::Int(3),
        ]
    );

    let positive_inclusive = RangeIterator::new(Value::from_i48(0), Value::from_i48(3), None, true)
        .expect("inclusive range");
    assert_eq!(
        collect_range(positive_inclusive),
        vec![
            RangeNumber::Int(0),
            RangeNumber::Int(1),
            RangeNumber::Int(2),
            RangeNumber::Int(3),
        ]
    );

    let negative_range = RangeIterator::new(
        Value::from_i48(10),
        Value::from_i48(0),
        Some(Value::from_i48(-2)),
        false,
    )
    .expect("negative range");
    assert_eq!(
        collect_range(negative_range),
        vec![
            RangeNumber::Int(10),
            RangeNumber::Int(8),
            RangeNumber::Int(6),
            RangeNumber::Int(4),
            RangeNumber::Int(2),
        ]
    );

    let empty_range = RangeIterator::new(
        Value::from_i48(5),
        Value::from_i48(10),
        Some(Value::from_i48(-1)),
        false,
    )
    .expect("descending over ascending bounds");
    assert!(collect_range(empty_range).is_empty());

    let float_range = RangeIterator::new(
        Value::from_i48(0),
        Value::from_f64(2.0),
        Some(Value::from_f64(0.5)),
        false,
    )
    .expect("float promoted range");
    assert!(float_range.is_float());
    assert_eq!(
        collect_range(float_range),
        vec![
            RangeNumber::Float(0.0),
            RangeNumber::Float(0.5),
            RangeNumber::Float(1.0),
            RangeNumber::Float(1.5),
        ]
    );

    let float_default_step =
        RangeIterator::new(Value::from_i48(0), Value::from_f64(2.0), None, false)
            .expect("float default step");
    assert_eq!(
        collect_range(float_default_step),
        vec![RangeNumber::Float(0.0), RangeNumber::Float(1.0)]
    );

    assert_range_error(
        RangeIterator::new(
            Value::from_i48(0),
            Value::from_i48(5),
            Some(Value::from_i48(0)),
            false,
        ),
        "Range step cannot be zero",
    );
    assert_range_error(
        RangeIterator::new(
            Value::from_i48(0),
            Value::from_i48(5),
            Some(Value::from_f64(-0.0)),
            false,
        ),
        "Range step cannot be zero",
    );
    assert_range_error(
        RangeIterator::new(Value::NIL, Value::from_i48(5), None, false),
        "Range bound must be a number, got nil",
    );
    assert_range_error(
        RangeIterator::new(Value::from_i48(0), Value::TRUE, None, false),
        "Range bound must be a number, got bool",
    );
    assert_range_error(
        RangeIterator::new(
            Value::from_i48(0),
            Value::from_i48(5),
            Some(Value::FALSE),
            false,
        ),
        "Range bound must be a number, got bool",
    );

    let error = compile_source("for i in 0..3 {\n    i = 1\n}\n")
        .expect_err("range loop variable is immutable");
    assert_eq!(error.status, ElaraStatus::ErrSyntax);
    assert_eq!(error.message, "Cannot assign to let binding 'i'");
}
