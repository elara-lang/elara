mod common;

use common::parse_ok;
use elara::compiler::{TailCallRuntime, TraceEntry, compile_module};
use elara::status::ElaraStatus;
use elara::value::Value;

fn compile_source(
    source: &str,
) -> Result<elara::compiler::CompiledModule, elara::compiler::CompileError> {
    let module = parse_ok(source);
    compile_module(&module)
}

#[test]
fn tail_calls_reuse_frames_and_are_disabled_when_a_defer_exists_in_the_function() {
    let compiled = compile_source(
        "fn target(x: int) -> int { return x }\n\
fn tail(x: int) -> int { return target(x) }\n\
fn concise(x: int) = target(x)\n\
fn with_defer(x: int) -> int {\n\
    defer { 1 }\n\
    return target(x)\n\
}\n\
fn nested_defer(x: int) -> int {\n\
    if true {\n\
        defer { 1 }\n\
    }\n\
    return target(x)\n\
}\n\
fn non_tail(x: int) -> int {\n\
    let y = target(x)\n\
    return y\n\
}\n\
fn closure_defer(x: int) -> int {\n\
    let f = fn() { defer { 1 } }\n\
    return target(x)\n\
}\n\
type Vec = struct { x: int }\n\
fn Vec:self_tail() -> int {\n\
    return self:self_tail()\n\
}\n",
    )
    .expect("tail call functions compile");

    let target = compiled.function("target").expect("target");
    assert!(!target.returns[0].direct_call);
    assert!(!target.returns[0].tail_call);

    let tail = compiled.function("tail").expect("tail");
    assert!(!tail.has_defer());
    assert!(tail.returns[0].direct_call);
    assert!(tail.returns[0].tail_call);

    let concise = compiled.function("concise").expect("concise");
    assert_eq!(concise.returns.len(), 1);
    assert!(concise.returns[0].direct_call);
    assert!(concise.returns[0].tail_call);

    let with_defer = compiled.function("with_defer").expect("with_defer");
    assert!(with_defer.has_defer());
    assert!(with_defer.returns[0].direct_call);
    assert!(!with_defer.returns[0].tail_call);

    let nested_defer = compiled.function("nested_defer").expect("nested_defer");
    assert!(nested_defer.has_defer());
    assert!(nested_defer.returns[0].direct_call);
    assert!(!nested_defer.returns[0].tail_call);

    let non_tail = compiled.function("non_tail").expect("non_tail");
    assert!(!non_tail.returns[0].direct_call);
    assert!(!non_tail.returns[0].tail_call);

    let closure_defer = compiled.function("closure_defer").expect("closure_defer");
    assert!(!closure_defer.has_defer());
    assert!(closure_defer.returns[0].tail_call);
    let literal = compiled
        .function("<anonymous>")
        .expect("anonymous deferred closure");
    assert!(literal.has_defer());

    let self_tail = compiled.function("self_tail").expect("self_tail");
    assert_eq!(self_tail.method_type.as_deref(), Some("Vec"));
    assert!(self_tail.returns[0].direct_call);
    assert!(self_tail.returns[0].tail_call);

    let mut runtime = TailCallRuntime::new();
    runtime.enter_frame("caller");
    assert_eq!(runtime.depth(), 1);
    assert_eq!(runtime.frame_names(), ["caller"]);
    runtime.tail_call("target").expect("tail call");
    assert_eq!(runtime.depth(), 1);
    assert_eq!(runtime.max_depth(), 1);
    assert_eq!(runtime.frame_names(), ["target"]);
    let returned = runtime
        .tail_call_native("native_fn", Value::from_i48(42))
        .expect("native tail call");
    assert_eq!(returned, Value::from_i48(42));
    assert_eq!(runtime.depth(), 1);
    assert_eq!(runtime.frame_names(), ["native_fn"]);
    assert_eq!(
        runtime.return_frame(Value::from_i48(42)).expect("return"),
        Value::from_i48(42)
    );
    assert_eq!(runtime.depth(), 0);
    assert_eq!(
        runtime.trace(),
        &[TraceEntry {
            function: "native_fn".to_string(),
            omitted_tail_calls: 2,
        }]
    );

    let error = TailCallRuntime::new()
        .tail_call("missing")
        .expect_err("no active frame");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "No active call frame");
}
