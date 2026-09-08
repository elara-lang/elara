mod common;

use common::parse_ok;
use elara::compiler::{CellStore, ClosureCapture, ClosureValue, CompiledFunction, compile_module};
use elara::status::ElaraStatus;
use elara::value::Value;

fn compile_source(
    source: &str,
) -> Result<elara::compiler::CompiledModule, elara::compiler::CompileError> {
    let module = parse_ok(source);
    compile_module(&module)
}

fn anonymous_capturing<'a>(
    compiled: &'a elara::compiler::CompiledModule,
    name: &str,
) -> Vec<&'a CompiledFunction> {
    compiled
        .functions
        .iter()
        .filter(|function| {
            function.name == "<anonymous>"
                && function.captures.iter().any(|capture| capture.name == name)
        })
        .collect()
}

#[test]
fn closures_share_mutable_captures_before_and_after_block_exit() {
    let compiled = compile_source(
        "fn outer() -> any {\n\
    var x = 1\n\
    const K = 5\n\
    let read_x = fn() { return x }\n\
    let write_x = fn() { x = 2 }\n\
    let read_after = fn() { return x }\n\
    let read_k = fn() { return K }\n\
    x = 3\n\
    return read_x\n\
}\n",
    )
    .expect("closures compile");

    let capturing_x = anonymous_capturing(&compiled, "x");
    assert_eq!(capturing_x.len(), 3);
    for function in capturing_x {
        let capture = function
            .captures
            .iter()
            .find(|capture| capture.name == "x")
            .expect("x capture");
        assert!(capture.mutable);
    }
    assert!(anonymous_capturing(&compiled, "K").is_empty());

    let mut store = CellStore::new();
    let (read_closure, write_closure) = {
        let x_cell = store.create_cell(Value::from_i48(1), true);
        let read_closure =
            ClosureValue::new("read_x", vec![ClosureCapture::new("x", x_cell, true)]);
        let write_closure =
            ClosureValue::new("write_x", vec![ClosureCapture::new("x", x_cell, true)]);
        (read_closure, write_closure)
    };

    assert_eq!(
        read_closure.read_captured(&store, "x"),
        Some(Value::from_i48(1))
    );
    write_closure
        .write_captured(&mut store, "x", Value::from_i48(2))
        .expect("write through closure");
    assert_eq!(
        read_closure.read_captured(&store, "x"),
        Some(Value::from_i48(2))
    );
    let stored_cell = write_closure.capture("x").expect("capture").cell;
    store
        .write(stored_cell, Value::from_i48(3))
        .expect("outer mutation");
    assert_eq!(
        read_closure.read_captured(&store, "x"),
        Some(Value::from_i48(3))
    );
    assert_eq!(
        write_closure.read_captured(&store, "x"),
        Some(Value::from_i48(3))
    );

    let immutable_cell = store.create_cell(Value::from_i48(5), false);
    let immutable_capture = ClosureValue::new(
        "read_k",
        vec![ClosureCapture::new("K", immutable_cell, false)],
    );
    let error = immutable_capture
        .write_captured(&mut store, "K", Value::from_i48(6))
        .expect_err("immutable capture must reject writes");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "Cannot assign to immutable binding");
}

#[test]
fn for_loop_and_block_lets_capture_distinct_cells_per_iteration() {
    let compiled = compile_source(
        "fn loop_closures() {\n\
    for i in 0..3 {\n\
        let captured_each = i\n\
        let read_i = fn() { return i }\n\
        let read_each = fn() { return captured_each }\n\
    }\n\
    {\n\
        var block_value = 1\n\
        let write_block = fn() { block_value = 5 }\n\
    }\n\
}\n",
    )
    .expect("loop closures compile");

    let loop_fn = compiled
        .function("loop_closures")
        .expect("loop_closures compiled");
    assert_eq!(loop_fn.loops.len(), 1);
    let capture_each = loop_fn
        .binding("captured_each")
        .expect("captured_each binding");
    assert!(capture_each.fresh_per_iteration);
    let block_value = loop_fn.binding("block_value").expect("block_value binding");
    assert!(!block_value.fresh_per_iteration);
    assert_eq!(anonymous_capturing(&compiled, "i").len(), 1);
    assert_eq!(anonymous_capturing(&compiled, "captured_each").len(), 1);
    let block_captures = anonymous_capturing(&compiled, "block_value");
    assert_eq!(block_captures.len(), 1);
    assert!(
        block_captures[0]
            .captures
            .iter()
            .any(|capture| capture.name == "block_value" && capture.mutable)
    );

    let mut store = CellStore::new();
    let mut loop_closures = Vec::new();
    for iteration in 0..3 {
        let cell = store.create_cell(Value::from_i48(iteration), false);
        let closure = ClosureValue::new("read_i", vec![ClosureCapture::new("i", cell, false)]);
        loop_closures.push((closure, cell));
    }
    let cell_ids: Vec<_> = loop_closures.iter().map(|(_, cell)| *cell).collect();
    let mut unique = cell_ids.clone();
    unique.sort_by_key(|cell| format!("{cell:?}"));
    unique.dedup();
    assert_eq!(unique.len(), 3);
    for (iteration, (closure, _)) in loop_closures.iter().enumerate() {
        assert_eq!(
            closure.read_captured(&store, "i"),
            Some(Value::from_i48(iteration as i64))
        );
    }

    let mut block_closures = Vec::new();
    for iteration in 0..2 {
        let cell = store.create_cell(Value::from_i48(10 * iteration), true);
        let closure = ClosureValue::new(
            "block",
            vec![ClosureCapture::new("block_value", cell, true)],
        );
        block_closures.push((closure, cell));
    }
    let first_cell = block_closures[0].1;
    block_closures[0]
        .0
        .write_captured(&mut store, "block_value", Value::from_i48(99))
        .expect("write first block cell");
    assert_eq!(
        block_closures[0].0.read_captured(&store, "block_value"),
        Some(Value::from_i48(99))
    );
    assert_eq!(
        block_closures[1].0.read_captured(&store, "block_value"),
        Some(Value::from_i48(10))
    );
    assert_ne!(first_cell, block_closures[1].1);
    assert_eq!(store.read(first_cell), Some(Value::from_i48(99)));
}
