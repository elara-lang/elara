mod common;

use core::cell::RefCell;
use core::ptr::{NonNull, null_mut};
use std::rc::Rc;

use common::parse_ok;
use elara::ast::{FnDecl, Module, StmtKind};
use elara::compiler::{
    CallError, CallStep, CompiledExprKind, check_arity, check_call_arguments, check_parameters,
    check_return_value, compile_module, dispatch_call, is_callable_value,
};
use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::types::resolve_module;
use elara::value::{GcHeader, InternPool, MapEntry, ObjString, ObjTable, ObjType, Value};

fn compile_source(
    source: &str,
) -> Result<elara::compiler::CompiledModule, elara::compiler::CompileError> {
    let module = parse_ok(source);
    compile_module(&module)
}

fn find_fn<'a>(module: &'a Module, name: &str) -> &'a FnDecl {
    for statement in &module.statements {
        if let StmtKind::Fn(decl) = &statement.kind
            && decl.name == name
        {
            return decl;
        }
    }
    panic!("missing function {name}");
}

#[test]
fn functions_enforce_strict_arity_and_parameter_type_checks() {
    let source = "\
fn mutual_a(n: int) -> int { return mutual_b(n) }\n\
fn mutual_b(n: int) -> int { return n }\n\
fn self_rec(n: int) -> int {\n\
    if n == 0 { return 0 }\n\
    return self_rec(n - 1)\n\
}\n\
fn concise(x: int) = x + 1\n\
let anon = fn(a: int) -> int = a + 1\n\
fn outer() {\n\
    fn local_fn(x: int) = local_fn(x)\n\
    return local_fn(1)\n\
}\n\
fn get_callee() -> any { return identity }\n\
fn identity(value: any) -> any { return value }\n\
fn arg(n: int) -> int { return n }\n\
var spread = [1, 2]\n\
let result = get_callee()(arg(1), ...spread, arg(2))\n";
    let compiled = compile_source(source).expect("functions compile");
    for name in [
        "mutual_a",
        "mutual_b",
        "self_rec",
        "concise",
        "outer",
        "local_fn",
        "get_callee",
        "identity",
        "arg",
    ] {
        assert!(compiled.function(name).is_some(), "missing function {name}");
    }
    let concise = compiled.function("concise").expect("concise");
    assert_eq!(concise.returns.len(), 1);
    let anon = compiled.function("<anonymous>").expect("anonymous");
    assert_eq!(anon.returns.len(), 1);
    let outer = compiled.function("outer").expect("outer");
    assert_eq!(outer.calls.len(), 1);
    assert!(compiled.function("mutual_a").expect("mutual_a").calls.len() == 1);
    assert!(compiled.function("self_rec").expect("self_rec").calls.len() == 1);

    let outer_call = compiled
        .calls
        .iter()
        .find(|call| call.arguments.len() == 3)
        .expect("outer call metadata");
    assert_eq!(outer_call.callee.kind, CompiledExprKind::Call);
    assert_eq!(outer_call.arguments.len(), 3);
    assert_eq!(outer_call.arguments[0].expr.kind, CompiledExprKind::Call);
    assert!(!outer_call.arguments[0].spread);
    assert!(matches!(
        outer_call.arguments[1].expr.kind,
        CompiledExprKind::Local { ref name, .. } if name == "spread"
    ));
    assert!(outer_call.arguments[1].spread);
    assert_eq!(outer_call.arguments[2].expr.kind, CompiledExprKind::Call);
    assert!(!outer_call.arguments[2].spread);
    assert_eq!(
        outer_call.steps,
        vec![
            CallStep::EvaluateCallee,
            CallStep::EvaluateArgument {
                index: 0,
                spread: false,
            },
            CallStep::EvaluateArgument {
                index: 1,
                spread: true,
            },
            CallStep::EvaluateArgument {
                index: 2,
                spread: false,
            },
        ]
    );
    assert!(outer_call.callee.span.start < outer_call.arguments[0].expr.span.start);
    assert!(outer_call.arguments[0].expr.span.start < outer_call.arguments[1].expr.span.start);
    assert!(outer_call.arguments[1].expr.span.start < outer_call.arguments[2].expr.span.start);

    let duplicate = compile_source("fn dup(a: int, a: int) {}\n").expect_err("duplicate param");
    assert_eq!(duplicate.status, ElaraStatus::ErrSyntax);
    assert_eq!(duplicate.message, "Duplicate parameter 'a'");
    let literal_duplicate =
        compile_source("let f = fn(x, x) = x\n").expect_err("duplicate literal param");
    assert_eq!(literal_duplicate.status, ElaraStatus::ErrSyntax);
    assert_eq!(literal_duplicate.message, "Duplicate parameter 'x'");

    let mut closure_header = GcHeader::new(ObjType::Closure, 0);
    let closure_value = Value::from_obj(
        NonNull::new(&raw mut closure_header).expect("non-null"),
        ObjType::Closure,
    );
    let mut native_header = GcHeader::new(ObjType::NativeFn, 0);
    let native_value = Value::from_obj(
        NonNull::new(&raw mut native_header).expect("non-null"),
        ObjType::NativeFn,
    );
    assert!(is_callable_value(closure_value));
    assert!(is_callable_value(native_value));
    assert!(!is_callable_value(Value::from_i48(1)));

    let invocations = Rc::new(RefCell::new(Vec::new()));
    let invocation_log = Rc::clone(&invocations);
    let mut invoke = move |callee: Value, args: &[Value]| -> Result<Value, CallError> {
        invocation_log.borrow_mut().push((callee, args.to_vec()));
        Ok(Value::from_i48(42))
    };
    assert_eq!(
        dispatch_call(closure_value, &[Value::from_i48(1)], &mut invoke).expect("closure call"),
        Value::from_i48(42)
    );
    assert_eq!(
        dispatch_call(native_value, &[], &mut invoke).expect("native call"),
        Value::from_i48(42)
    );
    assert_eq!(invocations.borrow().len(), 2);
    assert_eq!(
        invocations.borrow()[0],
        (closure_value, vec![Value::from_i48(1)])
    );
    assert_eq!(invocations.borrow()[1], (native_value, Vec::new()));

    let error = dispatch_call(Value::from_i48(1), &[], &mut invoke).expect_err("non-callable");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, "Attempt to call a non-function value (int)");
    let error = dispatch_call(Value::NIL, &[], &mut invoke).expect_err("non-callable nil");
    assert_eq!(error.message, "Attempt to call a non-function value (nil)");

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let call_key = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"__call")
        .expect("__call key");
    let call_key_value = Value::from_obj(call_key.cast::<GcHeader>(), ObjType::String);
    let mut meta_entries = [MapEntry {
        key: call_key_value,
        value: native_value,
        hash: 0,
        psl: 0,
        flags: 0,
    }];
    let mut metatable = ObjTable {
        header: GcHeader::new(ObjType::Table, 0),
        entries: meta_entries.as_mut_ptr(),
        metatable: null_mut(),
        gclist: null_mut(),
        count: 1,
        mask: 0,
        version: 0,
        flags: 0,
        reserved: [0; 8],
    };
    let mut callable_table = ObjTable {
        header: GcHeader::new(ObjType::Table, 0),
        entries: null_mut(),
        metatable: &raw mut metatable,
        gclist: null_mut(),
        count: 0,
        mask: 0,
        version: 0,
        flags: 0,
        reserved: [0; 8],
    };
    let callable_table_value = Value::from_obj(
        NonNull::new(&raw mut callable_table.header).expect("non-null"),
        ObjType::Table,
    );
    assert!(is_callable_value(callable_table_value));
    let arg = Value::from_i48(7);
    dispatch_call(callable_table_value, &[arg], &mut invoke).expect("__call dispatch");
    let recorded = invocations.borrow();
    let (called, forwarded) = recorded.last().expect("recorded invocation");
    assert_eq!(*called, native_value);
    assert_eq!(forwarded, &vec![callable_table_value, arg]);
    drop(recorded);

    let mut plain_table = ObjTable {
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
    let plain_table_value = Value::from_obj(
        NonNull::new(&raw mut plain_table.header).expect("non-null"),
        ObjType::Table,
    );
    assert!(!is_callable_value(plain_table_value));
    let error =
        dispatch_call(plain_table_value, &[], &mut invoke).expect_err("table without __call");
    assert_eq!(
        error.message,
        "Attempt to call a non-function value (table)"
    );

    let mut invalid_meta_entries = [MapEntry {
        key: call_key_value,
        value: Value::from_i48(1),
        hash: 0,
        psl: 0,
        flags: 0,
    }];
    let mut invalid_metatable = ObjTable {
        header: GcHeader::new(ObjType::Table, 0),
        entries: invalid_meta_entries.as_mut_ptr(),
        metatable: null_mut(),
        gclist: null_mut(),
        count: 1,
        mask: 0,
        version: 0,
        flags: 0,
        reserved: [0; 8],
    };
    let mut invalid_callable = ObjTable {
        header: GcHeader::new(ObjType::Table, 0),
        entries: null_mut(),
        metatable: &raw mut invalid_metatable,
        gclist: null_mut(),
        count: 0,
        mask: 0,
        version: 0,
        flags: 0,
        reserved: [0; 8],
    };
    let invalid_callable_value = Value::from_obj(
        NonNull::new(&raw mut invalid_callable.header).expect("non-null"),
        ObjType::Table,
    );
    assert!(!is_callable_value(invalid_callable_value));
    let error =
        dispatch_call(invalid_callable_value, &[], &mut invoke).expect_err("non-function __call");
    assert_eq!(error.message, "__call must be a function");

    // SAFETY: The string object on `all_objects` was allocated through `alloc`
    // by the interning pool.
    unsafe {
        let mut current = all_objects;
        while !current.is_null() {
            let next = (*current).next;
            if (*current).obj_type == ObjType::String {
                let string = current.cast::<ObjString>();
                let bytes = ObjString::alloc_size((*string).byte_len as usize);
                alloc.free_bytes(current.cast::<u8>(), bytes);
            }
            current = next;
        }
    }
    pool.clear_buckets(&mut alloc);
    assert_eq!(alloc.bytes_allocated, 0);

    let arity_module = parse_ok(
        "fn fixed(a: int, b: int) -> int { return a + b }\n\
fn variadic(a: int, ...rest) -> int { return a }\n\
fn opt(value: int?) -> int? = nil\n\
fn untyped(a, b) = a\n",
    );
    let types = resolve_module(&arity_module).expect("types resolve");
    let arity_compiled = compile_module(&arity_module).expect("arity functions compile");
    let fixed_compiled = arity_compiled.function("fixed").expect("fixed compiled");
    assert_eq!(fixed_compiled.fixed_params, 2);
    assert!(!fixed_compiled.variadic);
    let variadic_compiled = arity_compiled
        .function("variadic")
        .expect("variadic compiled");
    assert_eq!(variadic_compiled.fixed_params, 1);
    assert!(variadic_compiled.variadic);

    let fixed = find_fn(&arity_module, "fixed");
    let variadic = find_fn(&arity_module, "variadic");
    let opt = find_fn(&arity_module, "opt");
    let untyped = find_fn(&arity_module, "untyped");

    assert!(check_arity(2, false, 2).is_ok());
    assert_eq!(
        check_arity(2, false, 1).unwrap_err().message,
        "Wrong number of arguments: expected 2, got 1"
    );
    assert_eq!(
        check_arity(2, false, 3).unwrap_err().message,
        "Wrong number of arguments: expected 2, got 3"
    );
    assert!(check_arity(1, true, 1).is_ok());
    assert!(check_arity(1, true, 4).is_ok());
    assert_eq!(
        check_arity(1, true, 0).unwrap_err().message,
        "Wrong number of arguments: expected at least 1, got 0"
    );

    assert!(
        check_call_arguments(
            &fixed.params,
            &[Value::from_i48(1), Value::from_i48(2)],
            &types
        )
        .is_ok()
    );
    assert_eq!(
        check_call_arguments(&fixed.params, &[Value::from_i48(1)], &types)
            .unwrap_err()
            .message,
        "Wrong number of arguments: expected 2, got 1"
    );
    assert_eq!(
        check_call_arguments(
            &fixed.params,
            &[Value::from_i48(1), Value::from_f64(2.0)],
            &types,
        )
        .unwrap_err()
        .message,
        "Type mismatch: expected int, got float"
    );
    assert!(
        check_parameters(
            &fixed.params,
            &[Value::from_i48(1), Value::from_i48(2)],
            &types
        )
        .is_ok()
    );
    assert_eq!(
        check_parameters(
            &fixed.params,
            &[Value::from_i48(1), Value::from_f64(2.0)],
            &types,
        )
        .unwrap_err()
        .message,
        "Type mismatch: expected int, got float"
    );
    assert!(check_call_arguments(&opt.params, &[Value::NIL], &types).is_ok());
    assert!(check_call_arguments(&opt.params, &[Value::from_i48(1)], &types).is_ok());
    assert_eq!(
        check_call_arguments(&opt.params, &[Value::TRUE], &types)
            .unwrap_err()
            .message,
        "Type mismatch: expected int?, got bool"
    );
    assert!(
        check_call_arguments(
            &variadic.params,
            &[
                Value::from_i48(1),
                Value::from_f64(2.0),
                Value::from_bool(true)
            ],
            &types
        )
        .is_ok()
    );
    assert_eq!(
        check_call_arguments(&variadic.params, &[], &types)
            .unwrap_err()
            .message,
        "Wrong number of arguments: expected at least 1, got 0"
    );
    assert!(
        check_call_arguments(
            &untyped.params,
            &[Value::from_f64(1.0), Value::TRUE],
            &types,
        )
        .is_ok()
    );

    assert!(check_return_value(fixed.return_type.as_ref(), Value::from_i48(3), &types).is_ok());
    assert_eq!(
        check_return_value(fixed.return_type.as_ref(), Value::from_f64(3.0), &types)
            .unwrap_err()
            .message,
        "Type mismatch: expected int, got float"
    );
    assert!(check_return_value(opt.return_type.as_ref(), Value::NIL, &types).is_ok());
    assert!(check_return_value(opt.return_type.as_ref(), Value::from_i48(3), &types).is_ok());
    assert_eq!(
        check_return_value(opt.return_type.as_ref(), Value::TRUE, &types)
            .unwrap_err()
            .message,
        "Type mismatch: expected int?, got bool"
    );
    assert!(check_return_value(untyped.return_type.as_ref(), Value::TRUE, &types).is_ok());
}
