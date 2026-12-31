use super::harness::{
    assert_cli_fail, assert_cli_ok, eval_aot_ok, eval_err, eval_ok, run_cli_aot, run_cli_eval,
    run_cli_file,
};

const STRUCTS_ENUMS_RANGES: &str = "\
type Point = struct { x: int, y: int }\n\
fn Point:norm() -> int { return self.x * self.x + self.y * self.y }\n\
let p = Point { x: 3, y: 4 }\n\
print(type(p))\n\
print(p.x)\n\
print(p:norm())\n\
print(Point { x: 1, y: 2 } == Point { x: 1, y: 2 })\n\
\n\
type Shape = enum { Circle(radius: int), Empty }\n\
let s = Shape.Circle(7)\n\
print(type(s))\n\
print(match s { Shape.Circle(radius) => radius, Shape.Empty => 0 })\n\
\n\
var sum = 0\n\
for i in 0..4 { sum = sum + i }\n\
print(sum)\n\
var stepped = 0\n\
for i in 0..10:2 { stepped = stepped + i }\n\
print(stepped)\n";

pub fn cli_eval_and_file_print_arithmetic_and_interpolation() {
    assert_cli_ok(&run_cli_eval("print(1 + 2)\n"), "3\n");
    assert_cli_ok(
        &run_cli_file("let label = \"sum\"\nprint(\"{label}={1 + 2}\")\n"),
        "sum=3\n",
    );
}

pub fn cli_source_and_aot_print_the_same_output() {
    let source = "var total = 0\nfor value in [1, 2, 3] {\n    total += value\n}\nprint(total)\n";
    let from_source = run_cli_file(source);
    let from_aot = run_cli_aot(source);
    assert_cli_ok(&from_source, "6\n");
    assert_cli_ok(&from_aot, "6\n");
}

pub fn currently_working_language_subset_runs_from_source() {
    assert_cli_ok(
        &run_cli_file("let a = [1]\na:push(2)\nprint(#a, a[1])\n"),
        "2\t2\n",
    );
    assert_cli_ok(&run_cli_eval("print(bit.band(7, 3))\n"), "3\n");
    assert_cli_ok(
        &run_cli_file("defer { print(\"end\") }\nprint(\"body\")\n"),
        "body\nend\n",
    );
    assert_cli_ok(
        &run_cli_file(
            "let f = fiber.create(fn() { yield 1\nreturn 2 })\nlet (ok, v) = fiber.resume(f)\nprint(ok, v)\nlet (ok2, v2) = fiber.resume(f)\nprint(ok2, v2)\n",
        ),
        "true\t1\ntrue\t2\n",
    );
}

pub fn cli_reports_compile_and_type_errors_with_nonzero_exit() {
    assert_cli_fail(
        &run_cli_eval("print(unknown_name)\n"),
        "Undeclared identifier 'unknown_name'",
    );
    assert_cli_fail(
        &run_cli_eval("let x: int = \"no\"\nprint(x)\n"),
        "Type mismatch: expected int, got string",
    );
}

pub fn structs_enums_and_ranges_match_nominal_runtime_behavior() {
    let expected = "Point\n3\n25\ntrue\nShape\n7\n6\n20\n";
    assert_cli_ok(&run_cli_file(STRUCTS_ENUMS_RANGES), expected);
    assert_cli_ok(&run_cli_aot(STRUCTS_ENUMS_RANGES), expected);
}

pub fn elara_eval_runs_source_and_aot_and_reports_errors() {
    let exports = eval_ok("let x = 1\n");
    assert!(exports.is_obj_type(elara::value::ObjType::Table));
    let aot_exports = eval_aot_ok("let x = 1\n");
    assert!(aot_exports.is_obj_type(elara::value::ObjType::Table));

    let (status, message) = eval_err("print(unknown_name)\n");
    assert_eq!(status, elara::status::ElaraStatus::ErrSyntax);
    assert!(
        message.contains("Undeclared identifier 'unknown_name'"),
        "{message}"
    );

    let again = eval_ok("var n = 2\nn += 3\n");
    assert!(again.is_obj_type(elara::value::ObjType::Table));
}
