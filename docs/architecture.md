# Elara Architecture

Elara is a small embeddable scripting language with a register-based bytecode VM, incremental garbage collector, ahead-of-time bytecode compiler, and a C99/C++ host API. The design favors predictable memory layout and deterministic execution over dynamic reflection.

## Design Goals

Elara targets hosts that need compact embeddability with explicit types, strict lexical bindings, first-class tuples, and a compact bytecode container.

| Area | Elara design |
| --- | --- |
| Arrays | dense `array` objects, 0-based |
| Bindings | `let` immutable, `var` mutable, `const` folded |
| Types | optional annotations and gradual checks |
| Structs and enums | nominal descriptors with methods |
| Multiple values | immutable tuples |
| Errors | `pcall` tuples, `panic` payloads |
| Bytecode | `.elac` container with verifier |
| Host boundary | C99/C++ `elara.h` API |

## Runtime Values

Every runtime value is one tagged 64-bit word. Small integers use an inline tagged range, while larger integers allocate `ObjBoxedI64` cells. Boxed values keep arithmetic behavior uniform without widening every slot.

```text
Value(u64)
+--------------------------------------------------------------+
| tag + payload (NaN-boxed or immediate tags)                  |
+--------------------------------------------------------------+
  nil | bool | i48 int | float | light userdata | GC object pointer
                                              |
                                              v
                                  GcHeader + payload object
```

Heap object headers carry type tags, GC color bits, and an intrusive next pointer. Objects include `ObjString`, `ObjArray`, `ObjTable`, `ObjTuple`, `ObjStruct`, `ObjEnum`, `ObjClosure`, `ObjProto`, `ObjFiber`, `ObjUserdata`, and boxed integers.

### Strings

Strings use two tiers. Short and interned strings live in an intern pool and compare by pointer. Longer strings store owned bytes with a lazy hash. Both tiers expose the same byte-oriented string API.

### Arrays and Tables

`ObjArray` stores contiguous `Value` slots with a length and capacity. Negative reads normalize to `len - index`; writes at `len` append. `ObjTable` is a Robin Hood open-addressing hash map whose fixed header is 64 bytes. Tables are maps only; arrays are a separate type.

```text
ObjTable header (64 bytes)
+----------------+----------------+----------------+----------------+
| GcHeader       | entries        | metatable      | gclist         |
+----------------+----------------+----------------+----------------+
| count          | mask           | version        | flags          |
+----------------+----------------+----------------+----------------+
| reserved       | reserved       |
+----------------+----------------+
```

Each table entry stores a key, value, cached hash, probe distance, and flags. Iteration snapshots `version` and raises when structural mutation occurs.

### Structs, Enums and Tuples

Struct and enum descriptors hold field names, type descriptors, and an optional method table. Instances keep inline payload values after a fixed header. Tuples are immutable inline payloads with an arity; they are the only multi-value container and support destructuring and spread.

## Compiler and Bytecode

The compiler emits register bytecode with 68 opcodes. Lexical scopes resolve to local registers or upvalues. Constants are pooled per prototype, and nested functions become child prototypes referenced by `OP_CLOSURE`.

```text
module proto
  code:        instructions
  constants:   literals and names
  protos:      child function prototypes
  upvalues:    capture descriptors
  line_runs:   compressed line table
```

Fused comparison opcodes consume a trailing `OP_JMP`. Inline caches accelerate table reads, writes, field access, and method lookup without changing semantics.

### Calls, Tuples and Protected Calls

Calls pass arguments in consecutive registers; array forms support spread arguments. Results are single values, with tuples carrying multiple results. `OP_PCALL` invokes a callable in protected mode and returns `(bool, value)` tuples, skipping non-catchable limit errors.

Tail calls reuse the current `CallFrame` for direct calls in functions without `defer`. Upvalues are open while a frame is live and closed into heap cells when scopes or frames exit. `defer` entries execute in LIFO order on block exit, return, loop jumps, unwinding, and fiber termination.

### Fibers

Fibers are cooperative coroutines with their own stack and frame storage. `yield` suspends a fiber and passes a value out; `resume` delivers a value back into the suspended expression. Fiber status progresses through suspended, running, normal, and dead states.

## Garbage Collector

The collector is incremental tri-color mark and sweep. Roots include VM frames, open upvalues, module cache values, fibers, errors, host roots, and compiler temporaries.

```text
Pause -> Propagate -> Atomic -> Sweep -> Pause
   ^                                  |
   +----------------------------------+
```

Forward and backward barriers keep black objects from pointing to newly allocated or unlinked white objects. Weak tables with `__mode` of `"k"`, `"v"`, or `"kv"` are processed at the atomic boundary; white entries are evicted before sweeping. Userdata finalizers run once before sweep frees the object. Allocation failures trigger emergency collection and then report out-of-memory.

## Modules and Native Extensions

Module resolution checks the module cache, intrinsic modules, host native registry, host module loader, then the filesystem search path. Intrinsic names are fixed and cannot be shadowed.

```text
cache -> intrinsic -> native registry -> host loader -> search path
```

Search order for the CLI is script directory, current directory, `--lib` directories, local `elara.ini`, `ELARA_PATH`, and system ini. Candidate files are checked in `.elac`, `.ela`, `init.elac`, `init.ela`, then `.so` order. Exported tables are frozen and cached as singletons.

### Bytecode Container

`.elac` files start with a 32-byte header containing magic bytes, format version, endianness, pointer width, flags, payload length, and a CRC32C checksum. The payload contains a type table, module interface, compiler prototype tree, and line metadata. Loading verifies structure, indices, constants, control flow, and type tables before execution.

Native libraries are shared objects exporting `elara_open_lib`. The host loads them with symbol lookup, retains handles until state shutdown, and enforces capability bits before filesystem or native loading.

## Repository Layout

```text
elara/                  source package (library, elara, elarac)
demos/                  runnable language, C host, and native examples
docs/                   architecture, language, and C API guides
.make/                  build, test, packaging, and install scripts
target/debug/           debug artifacts
target/release/         release artifacts and libraries
dist/                   generated Debian packages
.cargo/config.toml      shared Cargo target directory
Makefile                root orchestrator delegating to elara/Makefile
```

The root `Makefile` delegates to `elara/Makefile`; component scripts under `.make/` implement debug builds, release builds, quality checks, installation, uninstallation, and `.make/deb.sh` packaging.
