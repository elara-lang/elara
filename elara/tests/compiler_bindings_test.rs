mod common;

use common::parse_ok;
use elara::ast::BindingKind;
use elara::compiler::{CompileError, ConstValue, compile_module};
use elara::status::ElaraStatus;

fn compile_source(source: &str) -> Result<elara::compiler::CompiledModule, CompileError> {
    let module = parse_ok(source);
    compile_module(&module)
}

fn assert_compile_error(source: &str, message: &str) {
    let error = compile_source(source).expect_err("expected compile error");
    assert_eq!(error.status, ElaraStatus::ErrSyntax, "source={source}");
    assert_eq!(error.message, message, "source={source}");
}

#[test]
fn let_is_immutable_var_is_mutable_and_const_is_inlined_without_a_register() {
    let source = "\
let a = 1\n\
let b\n\
var c = 2.0\n\
var d\n\
const K = 1 + 2 * 3\n\
const S = \"a\" + \"b\"\n\
const N = -K\n\
const T = not false\n\
const Q = 5 / 2\n\
const B = 5 & 3\n\
const C = 1 < 2\n\
let e = K\n\
fn calc(n: int) -> int {\n\
    let local = n\n\
    const LOCAL_C = 10\n\
    return local + LOCAL_C\n\
}\n";
    let module = compile_source(source).expect("bindings compile");

    let a = module.binding("a").expect("a");
    assert_eq!(a.kind, BindingKind::Let);
    assert!(!a.mutable);
    assert_eq!(a.register, Some(1));
    assert_eq!(a.const_value, None);
    assert!(!a.initialized_to_nil);

    let b = module.binding("b").expect("b");
    assert_eq!(b.kind, BindingKind::Let);
    assert!(!b.mutable);
    assert!(b.register.is_some());
    assert!(b.initialized_to_nil);

    let c = module.binding("c").expect("c");
    assert_eq!(c.kind, BindingKind::Var);
    assert!(c.mutable);
    assert_eq!(c.register, Some(3));
    assert!(!c.initialized_to_nil);

    let d = module.binding("d").expect("d");
    assert_eq!(d.kind, BindingKind::Var);
    assert!(d.mutable);
    assert!(d.register.is_some());
    assert!(d.initialized_to_nil);

    for (name, expected) in [
        ("K", ConstValue::Int(7)),
        ("S", ConstValue::String("ab".to_string())),
        ("N", ConstValue::Int(-7)),
        ("T", ConstValue::Bool(true)),
        ("Q", ConstValue::Float(2.5)),
        ("B", ConstValue::Int(1)),
        ("C", ConstValue::Bool(true)),
    ] {
        let binding = module.binding(name).expect(name);
        assert_eq!(binding.kind, BindingKind::Const);
        assert!(!binding.mutable);
        assert_eq!(binding.register, None, "const {name} must not allocate");
        assert_eq!(binding.const_value, Some(expected));
        assert!(!binding.initialized_to_nil);
    }

    assert_eq!(module.binding("e").expect("e").register, Some(5));
    assert_eq!(module.register_count, 6);

    let calc = module.function("calc").expect("calc function");
    let local = calc.binding("local").expect("local");
    assert_eq!(local.register, Some(1));
    assert_eq!(local.kind, BindingKind::Let);
    assert!(!local.mutable);
    let constant = calc.binding("LOCAL_C").expect("LOCAL_C");
    assert_eq!(constant.kind, BindingKind::Const);
    assert_eq!(constant.register, None);
    assert_eq!(constant.const_value, Some(ConstValue::Int(10)));
    assert_eq!(calc.register_count, 2);
}

#[test]
fn duplicate_bindings_self_init_undeclared_names_and_const_assignment_are_rejected() {
    assert_compile_error(
        "let x = 1\nlet x = 2\n",
        "Duplicate binding 'x' in this scope",
    );
    assert_compile_error(
        "let (a, a) = (1, 2)\n",
        "Duplicate binding 'a' in this scope",
    );
    assert_compile_error(
        "{\nlet x = 1\nlet x = 2\n}\n",
        "Duplicate binding 'x' in this scope",
    );
    assert!(compile_source("let x = 1\n{\nlet x = 2\n}\n").is_ok());

    for source in [
        "let x = x\n",
        "var x = x\n",
        "const C = C\n",
        "let (a, b) = (b, 1)\n",
        "let (x, y) = x\n",
    ] {
        assert_compile_error(source, "Cannot read local variable in its own initializer");
    }

    for (source, name) in [
        ("let y = missing\n", "missing"),
        ("missing\n", "missing"),
        ("missing = 1\n", "missing"),
        ("fn f() { return missing }\n", "missing"),
    ] {
        assert_compile_error(source, &format!("Undeclared identifier '{name}'"));
    }

    assert_compile_error("const K = 1\nK = 2\n", "Cannot assign to const 'K'");
    assert_compile_error("const K = 1\nK += 2\n", "Cannot assign to const 'K'");
    assert_compile_error("let x = 1\nx = 2\n", "Cannot assign to let binding 'x'");
    assert_compile_error("let x = 1\nx += 2\n", "Cannot assign to let binding 'x'");
    assert!(compile_source("var x = 1\nx = 2\nx += 3\n").is_ok());
    assert!(compile_source("print(1)\nlet print = 1\n").is_ok());

    for source in [
        "let x = 1\nconst C = x\n",
        "fn f() {}\nconst C = f()\n",
        "const C = \"a{1}\"\n",
        "const C = print(1)\n",
    ] {
        assert_compile_error(source, "const initializer must be a compile-time constant");
    }
}
