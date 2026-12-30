use super::harness::{assert_cli_fail, assert_cli_ok, run_cli_eval, run_cli_file};

const STRUCTS: &str = "\
type Point = struct { x: int, y: int }\n\
let p = Point { x: 3, y: 4 }\n\
print(type(p))\n\
print(p.x)\n";

const RANGES: &str = "\
var sum = 0\n\
for i in 0..4 { sum = sum + i }\n\
print(sum)\n";

const DEFER_RETURN: &str = "\
fn f() {\n\
  defer { print(\"deferred\") }\n\
  return 1\n\
}\n\
print(f())\n";

const CAPTURE_WRITE: &str = "\
var x = 1\n\
let f = fn() { x = 2 }\n\
f()\n\
print(x)\n";

const MATCH_OR: &str = "print(match 2 { 1 | 2 => \"ok\", _ => \"no\" })\n";

const SPREAD: &str = "\
fn sum(...xs) {\n\
  var t = 0\n\
  for v in xs { t = t + v }\n\
  return t\n\
}\n\
print(sum(...[1, 2, 3]))\n";

const MATH_ABS: &str = "print(math.abs(-3))\n";

const NESTED_YIELD: &str = "\
fn inner() {\n\
  let x = yield 1\n\
  return x + 10\n\
}\n\
let f = fiber.create(fn() { return inner() })\n\
let (ok1, v1) = fiber.resume(f)\n\
print(ok1, v1)\n\
let (ok2, v2) = fiber.resume(f, 5)\n\
print(ok2, v2)\n";

const GRADUAL_INT: &str = "\
fn f(x: any) {\n\
  let n: int = x\n\
  print(n)\n\
}\n\
f(\"s\")\n";

pub fn pending_p0_source_programs_currently_miss_spec_behavior() {
    // Temporary lock of known production defects. Later issue PRs must update
    // this test when they make the matching ignored spec assertions pass.
    assert_cli_ok(&run_cli_file(STRUCTS), "table\n3\n");
    assert_cli_fail(&run_cli_file(RANGES), "Cannot iterate over nil");
    assert_cli_ok(&run_cli_file(DEFER_RETURN), "1\n");
    assert_cli_ok(&run_cli_file(CAPTURE_WRITE), "1\n");
    assert_cli_ok(&run_cli_eval(MATCH_OR), "no\n");
    assert_cli_fail(&run_cli_file(SPREAD), "Cannot iterate over nil");
    assert_cli_fail(
        &run_cli_eval(MATH_ABS),
        "Attempt to call a non-function value (nil)",
    );
    let nested = run_cli_file(NESTED_YIELD);
    assert_eq!(nested.code, 0, "stderr={}", nested.stderr);
    assert!(nested.stdout.contains("true\t1\n"), "{}", nested.stdout);
    assert!(
        nested
            .stdout
            .contains("false\tAttempt to perform '+' on nil and int\n"),
        "{}",
        nested.stdout
    );
    assert_cli_ok(&run_cli_file(GRADUAL_INT), "s\n");
}

pub fn structs_enums_and_ranges_match_nominal_runtime_behavior() {
    assert_cli_ok(&run_cli_file(STRUCTS), "Point\n3\n");
    assert_cli_ok(&run_cli_file(RANGES), "6\n");
}

pub fn defer_runs_on_return() {
    assert_cli_ok(&run_cli_file(DEFER_RETURN), "deferred\n1\n");
}

pub fn captured_writes_update_shared_upvalues() {
    assert_cli_ok(&run_cli_file(CAPTURE_WRITE), "2\n");
}

pub fn match_or_patterns_try_each_alternative() {
    assert_cli_ok(&run_cli_eval(MATCH_OR), "ok\n");
}

pub fn call_spread_expands_array_arguments() {
    assert_cli_ok(&run_cli_file(SPREAD), "6\n");
}

pub fn prelude_math_abs_is_callable_from_source() {
    assert_cli_ok(&run_cli_eval(MATH_ABS), "3\n");
}

pub fn nested_yield_resumes_with_the_resume_value() {
    assert_cli_ok(&run_cli_file(NESTED_YIELD), "true\t1\ntrue\t15\n");
}

pub fn gradual_int_annotation_rejects_string_at_runtime() {
    assert_cli_fail(
        &run_cli_file(GRADUAL_INT),
        "Type mismatch: expected int, got string",
    );
}
