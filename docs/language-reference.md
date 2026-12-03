# Elara Language Reference

Elara is a lexically scoped, gradually typed scripting language compiled to register bytecode. This reference summarizes the syntax, runtime semantics, modules, standard library, and command-line tools.

## Lexical Structure

Source files are UTF-8. The lexer skips whitespace, line comments `//`, and nested block comments `/* ... */`. Identifiers start with a letter or underscore and continue with letters, digits, or underscores. Numeric literals support decimal, `0x` hexadecimal, `0o` octal, `0b` binary, underscores, floats, and exponents.

Strings come in three forms: double-quoted strings with escapes and `{expr}` interpolation, triple-quoted multiline strings with interpolation, and single-quoted raw strings. Escapes include `\n`, `\r`, `\t`, `\0`, `\\`, `\"`, `\{`, `\}`, `\xHH`, and `\u{...}`.

### Keywords

The 29 keywords are:

```text
and as break const continue defer else enum export false fn for if import in
let loop match nil not or return self struct true type var while yield
```

### Operators

Operators and punctuation include:

```text
+  -  *  /  %  **  &  |  ^  <<  >>
== != < <= > >= and or not ?? ?: in #
=  += -= *= /= %= **= &= |= ^= <<= >>=
.. ..= ... -> : ; , . ( ) [ ] { }
```

Precedence follows conventional arithmetic, bitwise, comparison, logical short-circuit `and`/`or`, and the null-coalescing operator `??`. `not` is unary; `#` returns array/table/string length; `in` tests membership; `?:` is a conditional expression.

## Types and Declarations

Type annotations are optional. Unannotated bindings and parameters have type `any`. Built-in type names are `any`, `nil`, `bool`, `int`, `float`, `string`, `array`, `table`, `tuple`, `function`, `fiber`, and `userdata`.

```elara
let count: int = 3
var total: int = 0
const LIMIT: int = 10

type Point = struct { x: int, y: int }
type Shape = enum { Circle(radius: int), Empty }

fn Point:norm() -> int {
    return self.x * self.x + self.y * self.y
}
```

Structs and enums are nominal types. Struct literal syntax is `Point { x: 1, y: 2 }`; enum variants are constructed as `Shape.Circle(4)` or `Shape.Empty`. Methods are declared with `fn Type:name(...)`, receive an implicit immutable `self`, and are invoked with `object:name(...)`.

Optional annotations are checked gradually. Failed checks report type errors; `any` is compatible with every type. Tuple values use `(a, b)` and `(a,)`; parentheses around a single expression without a comma are grouping.

## Bindings and Destructuring

`let` introduces immutable bindings, `var` introduces mutable bindings, and `const` is a compile-time constant folded without a runtime slot. Assigning to `let` or `const` is a syntax error. Destructuring supports tuples, arrays, structs, enums, wildcards, and alternative patterns.

```elara
let (left, right) = (10, 20)
let [first, second, ..rest] = [1, 2, 3, 4]
let Point { x, y } = Point { x: 3, y: 4 }
```

`let x` or `var x` without an initializer produces `nil`. Shadowing is allowed in nested blocks but duplicate bindings in one block are rejected. There is no implicit global table; every identifier must resolve to a lexical binding, upvalue, parameter, `self`, module binding, or prelude name.

## Control Flow

`if` is an expression and a statement, with optional `else if` and `else` branches. `while`, `loop`, and `for` are loops; `break` and `continue` target the innermost loop. `for` iterates numeric ranges with optional step or arrays, tables, and strings.

```elara
let label = if total > 5 { "large" } else { "small" }
for i in 0..10:2 {
    total += i
}
for index, value in [10, 20] {
    print(index, value)
}
```

Statement separators are newlines or `;`. A trailing semicolon suppresses a block value. `return` returns from the innermost function or method; top-level `return` is a syntax error.

## Patterns and Match

Patterns include `_`, bindings, literals, tuples, arrays with `..rest` or `..`, struct fields, enum variants, type annotations, alternative patterns, and guards. `match` evaluates its subject once and selects the first matching arm; guards run after pattern bindings and failing guards continue to the next arm.

```elara
let name = match shape {
    Shape.Circle(radius) if radius > 0 => "circle:{radius}",
    Shape.Circle(_) => "empty-circle",
    Shape.Empty => "empty",
    _ => "other",
}
let head = match numbers {
    [first, ..] if first > 0 => first,
    _ => 0,
}
```

If no arm matches, runtime raises `Non-exhaustive match`. Pattern failures in `let`/`var` raise `Pattern match failed`.

## Functions, Closures and Tail Calls

Functions are declared with `fn name(params) -> ReturnType { ... }` or an expression body `fn f(x: int) = x + 1`. Function literals use `fn(params) { ... }`. Parameters are immutable, names are unique, and calls have strict arity. Variadic parameters use `...rest` and receive a fresh array; spread arguments use `...expr`.

```elara
fn make_adder(base: int) -> any {
    return fn(offset: int) { return base + offset }
}
let add_five = make_adder(5)
assert(add_five(7) == 12)

fn countdown(n: int, acc: int) -> int {
    if n == 0 { return acc }
    return countdown(n - 1, acc + 1)
}
```

Closures capture upvalues shared with enclosing scopes. A direct call returned from a function without `defer` is compiled as a tail call and reuses the current frame. Methods are functions with an implicit `self` and are invoked with `:`.

## Arrays, Tables and Metamethods

Arrays are dense 0-based sequences; negative read indices normalize to `len + index`; writing at `len` appends. Tables are hash maps with string, numeric, boolean, and other valid keys; `#` returns length, `in` tests membership, and dot access is string-key sugar.

```elara
let numbers = [1, 2, 3]
assert(numbers[0] == 1)
assert(numbers[-1] == 3)
numbers[3] = 4
assert(#numbers == 4)

let meta = {
    __add: fn(left, right) { return { x: left.x + right.x } },
    __index: fn(target, key) { return "missing:{key}" },
    __tostring: fn(target) { return "Vec({target.x})" },
}
let left = { x: 1 }
table.set_metatable(left, meta)
let summed = left + left
print(tostring(summed))
```

Metatables support `__index`, `__newindex`, arithmetic metamethods (`__add`, `__sub`, `__mul`, `__div`, `__mod`, `__pow`), comparison (`__eq`, `__lt`, `__le`), `__len`, `__call`, `__tostring`, `__close`, and `__mode` for weak tables (`k`, `v`, `kv`). Frozen tables reject mutation with `Cannot modify frozen table`. Iteration detects structural mutation.

## Defer and Cleanup

`defer { ... }` registers a zero-argument closure and `defer let name = expr` / `defer var name = expr` registers a close binding. Entries run in strict LIFO order on block exit, `return`, `break`, `continue`, error unwinding, and fiber termination. Close bindings invoke `__close(self, err)`; `nil` and `false` are ignored. Functions containing `defer` are not tail-call optimized.

```elara
fn use_resource() {
    defer { print("cleanup") }
    defer let resource = make_resource()
    print("working")
}
```

## Errors and pcall

Runtime errors carry a status and message; `panic(value)` raises an arbitrary payload. `pcall(fn, ...args)` is a special form returning `(true, result)` on success or `(false, error)` on a catchable failure. Limit errors such as gas exhaustion and out-of-memory are not caught by `pcall`.

```elara
let (ok, value) = pcall(fn() { panic({ code: 7 }) })
assert(not ok)
assert(value.code == 7)
let (assert_ok, message) = pcall(assert, false, "failed")
assert(not assert_ok)
```

## Fibers

`fiber.create(fn)` returns a suspended fiber; the function takes zero or one parameter. `fiber.resume(fiber, value?)` returns `(true, yielded_or_returned)` or `(false, error)`. `yield(expr)` suspends the current fiber and returns the value passed to the next `resume`. `fiber.status(fiber)` returns `"suspended"`, `"running"`, `"normal"`, or `"dead"`.

```elara
fn stage(input: int) -> int {
    let received = yield(input + 1)
    return received * 2
}
let worker = fiber.create(stage)
let (ok, first) = fiber.resume(worker, 4)
let (done, result) = fiber.resume(worker, 10)
print(ok, first, done, result, fiber.status(worker))
```

## Modules and Search Path

Modules support namespace imports and named imports. Exports declare values, functions, constants, and types; exported tables are frozen and cached as singletons. Intrinsic module names cannot be shadowed.

```elara
import "lib/math_ext" as math_ext
import { SCALE, Point, make_point } from "lib/math_ext"

let point = make_point(2, 5)
assert(point:sum() == 7)
```

Module resolution checks cache, intrinsic modules, host native registry, host module loader, and filesystem search paths. The CLI search order is script directory, `.`, `--lib` directories, local `elara.ini`, `ELARA_PATH`, and system ini. Candidates are tried as `.elac`, `.ela`, `init.elac`, `init.ela`, and `.so`. Native `.so` modules export `elara_open_lib` and are disabled under `--sandbox`.

Error diagnostics include `Module not found: 'name'`, `Circular module dependency detected: 'name'`, and `Relative import requires a file anchor`. `elara.ini` supports `lib_path` entries resolved against the ini directory.

## Command-Line Tools

`elara` options include `-e <code>`, `--gas <N>`, `--mem-limit <N>`, `--sandbox`, `--lib <dir>`, `--disasm`, `--version`/`-v`, `--help`/`-h`, and `--` to end option parsing. With no script it starts the REPL with `elara> ` and `....> ` prompts; values are printed through `tostring`, and `:help` / `:quit` are available.

```bash
./target/release/elara --lib demos demos/01_syntax_and_interpolation.ela
./target/release/elara -e 'print("hello")'
./target/release/elara --sandbox --gas 100000 --mem-limit 8388608 script.ela
./target/release/elarac -o build.elac script.ela
./target/release/elarac --strip --check --disasm script.ela
```

`elarac` options are `-o <out.elac>`, `--strip`, `--check`, `--disasm`, and `--lib <dir>`; it compiles one module and writes `.elac` bytecode unless `--check` is given. Bytecode headers use version `0x01.0x00` and are verified before execution.

## Prelude and Standard Library

Prelude names are available in every module without import: `print`, `type`, `tostring`, `tonumber`, `int`, `float`, `bool`, `assert`, `panic`, and `pcall`. Intrinsic modules are:

| Module | Purpose |
| --- | --- |
| math | numeric constants, rounding, transcendental functions, min/max, random |
| string | byte indexing, slicing, searching, replacement, UTF-8 helpers |
| array | 0-based push/pop/insert/remove/slice/join/sort/copy helpers |
| table | keys/values/clone/delete/clear/metatables/freeze helpers |
| bit | 64-bit shifts, rotations, bitwise operations, counts, byte swaps |
| sys | arguments, environment variables, clock/memory/gas/version telemetry |
| fiber | cooperative create/resume/yield/status |
| gc | collect/step/bytes_used/pause budget controls |

`sys.version` returns `Elara 1.0.0`. Standard-library values and operations follow strict type errors with exact messages; arithmetic wraps 64-bit integers and mixed numeric operations promote to float.

## Configuration

`elara.ini` is an optional module-search configuration file. Supported keys are `lib_path` (a list of directories or paths separated by the platform path separator); paths resolve relative to the ini file directory. `ELARA_PATH` adds search directories for the CLI, and `ELARA_SYS_INI` names an additional system ini file. The runtime has no package manifest, lockfile, solver, or remote registry.
