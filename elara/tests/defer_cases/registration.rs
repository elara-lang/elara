use elara::compiler::{CompiledDeferKind, compile_module};
use elara::parser::parse_module;
use elara::status::ElaraStatus;

pub fn defer_blocks_and_bindings_run_in_strict_lifo_order_on_block_exit() {
    let module = parse_module(
        "fn cleanup(a: int) -> int {\n\
    var count = 1\n\
    defer { let captured = a + count; count = 2 }\n\
    {\n\
        defer let (first, second) = (a, a)\n\
        defer var later = a\n\
        defer let uninitialized\n\
        later = 5\n\
        return a\n\
    }\n\
}\n",
    )
    .expect("defer registration source parses");
    let compiled = compile_module(&module).expect("defer registration compiles");
    let cleanup = compiled.function("cleanup").expect("cleanup function");
    let count_register = cleanup.binding("count").expect("count").register;

    assert_eq!(cleanup.defers.len(), 5);
    let CompiledDeferKind::Block { function, register } = &cleanup.defers[0].kind else {
        panic!("expected block defer");
    };
    assert_eq!(function, "<defer:0>");
    assert_eq!(*register, 2);

    let hidden = compiled.function(function).expect("hidden defer closure");
    assert_eq!(hidden.fixed_params, 0);
    assert!(!hidden.variadic);
    assert!(hidden.method_type.is_none());
    assert!(compiled.binding(function).is_none());
    assert_eq!(
        hidden
            .captures
            .iter()
            .map(|capture| (capture.name.as_str(), capture.mutable))
            .collect::<Vec<_>>(),
        [("a", false), ("count", true)]
    );
    let a_register = hidden
        .captures
        .iter()
        .find(|capture| capture.name == "a")
        .and_then(|capture| capture.register);
    assert_eq!(a_register, Some(0));
    assert_eq!(count_register, Some(1));
    assert!(
        hidden
            .captures
            .iter()
            .any(|capture| capture.name == "count" && capture.register == count_register)
    );
    assert_eq!(
        hidden
            .binding("captured")
            .expect("captured binding")
            .register,
        Some(0)
    );
    assert!(cleanup.binding("captured").is_none());

    let expected_closes = [
        ("first", false, false),
        ("second", false, false),
        ("later", true, false),
        ("uninitialized", false, true),
    ];
    for (defer, (expected_name, mutable, initialized_to_nil)) in
        cleanup.defers[1..].iter().zip(expected_closes)
    {
        let CompiledDeferKind::Close { name, register } = &defer.kind else {
            panic!("expected close defer");
        };
        assert_eq!(name, expected_name);
        let binding = cleanup.binding(name).expect("close binding");
        assert_eq!(binding.mutable, mutable);
        assert_eq!(binding.initialized_to_nil, initialized_to_nil);
        assert_eq!(*register, binding.register);
    }
    assert_eq!(
        cleanup.defers[3].kind,
        CompiledDeferKind::Close {
            name: "later".to_string(),
            register: cleanup.binding("later").expect("later").register,
        }
    );
    assert_eq!(
        cleanup.returns[0].defer_order,
        [4, 3, 2, 1, 0],
        "exit order must be strict reverse registration order"
    );

    let error = compile_module(
        &parse_module("fn invalid() {\n    defer const value = 1\n}\n").expect("const source"),
    )
    .expect_err("defer const must fail");
    assert_eq!(error.status, ElaraStatus::ErrSyntax);
    assert_eq!(error.message, "defer requires let or var binding");
}
