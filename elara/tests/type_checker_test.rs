mod common;

use common::parse_ok;
use elara::status::ElaraStatus;
use elara::types::{TypeError, check_module, resolve_module};

fn check_source(source: &str) -> Result<(), TypeError> {
    let module = parse_ok(source);
    let types = resolve_module(&module).expect("type declarations resolve");
    check_module(&module, &types)
}

fn assert_mismatch(source: &str, message: &str) {
    let error = check_source(source).unwrap_err();
    assert_eq!(error.status, ElaraStatus::ErrType, "source={source}");
    assert_eq!(error.message, message, "source={source}");
}

#[test]
fn static_checker_reports_type_mismatch_with_exact_message() {
    assert_mismatch(
        "let x: int = 1.0\n",
        "Type mismatch: expected int, got float",
    );
    assert_mismatch(
        "let x: int = \"bad\"\n",
        "Type mismatch: expected int, got string",
    );
    assert_mismatch("let x: int = nil\n", "Type mismatch: expected int, got nil");
    assert_mismatch(
        "let x: int? = 1.5\n",
        "Type mismatch: expected int?, got float",
    );
    assert!(check_source("let x: int? = nil\n").is_ok());
    assert!(check_source("let x: int? = 1\n").is_ok());

    assert_mismatch(
        "type Id = int\nlet x: Id = \"bad\"\n",
        "Type mismatch: expected int, got string",
    );
    assert_mismatch("let x: Missing = 1\n", "Unknown type 'Missing'");
    assert_mismatch(
        "var x: int = 1\nx = \"bad\"\n",
        "Type mismatch: expected int, got string",
    );
    assert_mismatch(
        "fn f(x: int) -> int { return x }\nlet y = f(\"bad\")\n",
        "Type mismatch: expected int, got string",
    );
    assert_mismatch(
        "fn f(x: int) -> int { return \"bad\" }\n",
        "Type mismatch: expected int, got string",
    );
    assert_mismatch(
        "fn f() -> int = \"bad\"\n",
        "Type mismatch: expected int, got string",
    );
    assert_mismatch(
        "fn f() -> int { return }\n",
        "Type mismatch: expected int, got nil",
    );
    assert_mismatch(
        "fn f() -> int { let x = 1 }\n",
        "Function 'f' must return 'int'",
    );
    assert!(check_source("fn f() -> int? { let x = 1 }\n").is_ok());
    assert!(check_source("fn f() -> any {}\n").is_ok());
    assert!(check_source("fn f() -> nil {}\n").is_ok());
    assert!(check_source("fn f() -> int { if true { return 1 } else { return 2 } }\n").is_ok());

    assert_mismatch(
        "type Point = struct { x: int }\nlet p = Point { x: \"bad\" }\n",
        "Type mismatch: expected int, got string",
    );
    assert_mismatch(
        "type Point = struct { x: int }\nlet p: Point = Point { x: 1 }\nlet q: int = p\n",
        "Type mismatch: expected int, got Point",
    );
    assert_mismatch(
        "type Point = struct { x: int }\nlet p: Point = Point { x: 1 }\np.x = \"bad\"\n",
        "Type mismatch: expected int, got string",
    );
    assert_mismatch(
        "type Shape = enum { Circle(radius: float), None }\nlet s = Shape.Circle()\n",
        "Variant 'Circle' expects 1 fields, got 0",
    );
    assert_mismatch(
        "type Shape = enum { Circle(radius: float), None }\nlet s = Shape.Circle(\"bad\")\n",
        "Type mismatch: expected float, got string",
    );
    assert_mismatch(
        "let t: (int, string) = (1, 2)\n",
        "Type mismatch: expected (int, string), got (int, int)",
    );
}

#[test]
fn untyped_code_is_never_checked_and_any_is_compatible_everywhere() {
    let source = "\
fn add(a, b) {\n\
    return a + b\n\
}\n\
let x = 1.0\n\
var y = \"text\"\n\
y = 42\n\
x = true\n\
let z: any = 1\n\
let q: any = \"s\"\n\
let r: int = z\n\
let s: (int, string)? = nil\n\
fn pass_any(value: any) -> int {\n\
    return value\n\
}\n\
fn take_any(value: int) -> any {\n\
    return value\n\
}\n\
fn annotated_return(a: int) -> int {\n\
    return a\n\
}\n\
let n = annotated_return(1)\n";
    assert!(check_source(source).is_ok());
}
