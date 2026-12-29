use std::cell::RefCell;
use std::rc::Rc;

use elara::compiler::{
    CompiledDeferKind, DeferFailure, DeferRuntime, LoopControlKind, compile_module,
};
use elara::parser::parse_module;
use elara::value::{GcHeader, ObjType, Value};

use super::support::function_value;

pub fn defer_inside_loop_body_runs_per_iteration_and_disables_tail_calls_for_the_function() {
    let module = parse_module(
        "fn target(x: int) -> int { return x }\n\
fn loop_defer(n: int) -> int {\n\
    for i in 0..n {\n\
        defer { i }\n\
        if i == 0 {\n\
            continue\n\
        }\n\
        if i == 1 {\n\
            break\n\
        }\n\
    }\n\
    return target(n)\n\
}\n",
    )
    .expect("loop defer source parses");
    let compiled = compile_module(&module).expect("loop defer compiles");
    let function = compiled
        .function("loop_defer")
        .expect("loop_defer function");
    assert_eq!(function.defers.len(), 1);
    let CompiledDeferKind::Block {
        function: hidden_name,
        register,
    } = &function.defers[0].kind
    else {
        panic!("expected block defer");
    };
    let hidden = compiled
        .function(hidden_name)
        .expect("hidden defer closure");
    assert_eq!(hidden.fixed_params, 0);
    assert!(
        hidden
            .captures
            .iter()
            .any(|capture| capture.name == "i" && capture.register.is_some())
    );
    let loop_id = function.loops[0].id;
    let body_close = function
        .closes
        .iter()
        .find(|close| close.per_iteration)
        .expect("loop body close point");
    assert_eq!(body_close.loop_id, Some(loop_id));
    assert_eq!(body_close.defer_order, [0]);
    assert_eq!(body_close.first_register, Some(*register));
    assert_eq!(function.loop_controls.len(), 2);
    for control in &function.loop_controls {
        assert!(matches!(
            control.kind,
            LoopControlKind::Continue | LoopControlKind::Break
        ));
        assert_eq!(control.defer_order, [0]);
        assert_eq!(control.close_register, Some(*register));
    }
    let return_stmt = &function.returns[0];
    assert!(return_stmt.direct_call);
    assert!(!return_stmt.tail_call);
    assert!(return_stmt.defer_order.is_empty());
    assert!(return_stmt.close_register.is_none());

    let mut block_header = GcHeader::new(ObjType::Closure, 0);
    let block = function_value(&mut block_header);
    let calls = Rc::new(RefCell::new(Vec::new()));
    let mut invoke = {
        let calls = Rc::clone(&calls);
        move |callee: Value, args: &[Value]| -> Result<Value, DeferFailure> {
            calls.borrow_mut().push((callee, args.to_vec()));
            Ok(Value::NIL)
        }
    };
    let mut runtime = DeferRuntime::new();
    runtime.enter_frame();
    for iteration in 0..3 {
        runtime.enter_scope();
        runtime.push_block(block);
        match iteration {
            0 => runtime
                .exit_block(&mut invoke)
                .expect("normal loop iteration exit"),
            1 => runtime
                .continue_to(1, &mut invoke)
                .expect("continue closes body"),
            _ => runtime.break_to(1, &mut invoke).expect("break closes body"),
        }
    }
    assert_eq!(calls.borrow().len(), 3);
    assert!(
        calls
            .borrow()
            .iter()
            .all(|(callee, args)| *callee == block && args.is_empty())
    );
    runtime
        .return_from_frame(&mut invoke)
        .expect("function return after loop");
    assert_eq!(runtime.frame_depth(), 0);
    assert_eq!(runtime.scope_depth(), 0);
    assert_eq!(calls.borrow().len(), 3);
}
