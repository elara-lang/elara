# Elara C FFI Guide

The C API in `elara/include/elara.h` lets C99 and C++ hosts embed Elara through an opaque state handle, direct value manipulation, native callbacks, typed userdata, and modules. The API is versioned by `ELARA_API_VERSION` and `elara_abi_version()`.

## Prerequisites and Linking

Include `elara.h` from `elara/include` or the installed include directory. The header is C99-compatible and guarded for C++.

```bash
cc -std=c99 -Wall -Wextra -Werror -Ielara/include host.c target/release/libelara.a -lm -lpthread -ldl -o host
cc -std=c99 -Wall -Wextra -Werror -Ielara/include host.c -Ltarget/release -lealara -Wl,-rpath,target/release -o host
cc -shared -fPIC -Ielara/include native_lib.c -o native_lib.so
```

On Linux, the static archive requires `-lm -lpthread -ldl` when linking. Hosts that load `.so` native modules must export `elara_*` symbols (`-Wl,--export-dynamic`) or link the shared library. Check the ABI at startup:

```c
#include "elara.h"

if (elara_abi_version() != ELARA_API_VERSION) {
    fprintf(stderr, "Elara ABI version mismatch\n");
    return 1;
}
```

Host discovery conventions look for an installed prefix in `ELARA_PREFIX` (or `/usr/local` when it contains `include/elara.h` and `lib/libelara.*`), then a sibling checkout from `ELARA_ROOT` or `../elara` with `elara/include/elara.h`, `target/release/libelara.a`, and `target/release/libelara.so`.

## Configuration and Lifecycle

`elara_default_config()` returns a configuration with the default allocator, unlimited gas and memory, a pause budget of microseconds, the embedded default capability mask, and a deterministic hash seed. Override only the fields the host needs.

```c
elara_Config config = elara_default_config();
config.capabilities = ELARA_CAP_SAFE_DEFAULT | ELARA_CAP_STDIO;
config.gas_limit = 1000000;
config.mem_limit_bytes = 8u * 1024u * 1024u;

elara_State* state = elara_open_with_config(&config);
if (state == NULL) {
    return 1;
}
/* use state */
elara_close(state);
```

`elara_open()` uses the default configuration. `elara_close` releases the heap, module cache, host handlers, and retained native library handles. Limits can be changed with `elara_set_gas_limit`, `elara_get_gas_remaining`, `elara_set_mem_limit`, and `elara_get_bytes_allocated`.

Capability bits are `ELARA_CAP_MATH`, `ELARA_CAP_STRING`, `ELARA_CAP_TABLE`, `ELARA_CAP_BIT`, `ELARA_CAP_SYS_ENV`, `ELARA_CAP_STDIO`, and `ELARA_CAP_NATIVE`. `ELARA_CAP_SAFE_DEFAULT` includes math, string, table, and bit; `ELARA_CAP_ALL` enables every module and host facility. Fiber and GC modules are always available.

## Values and Containers

Values are opaque `elara_Value` handles. Constructors and inspectors cover nil, booleans, integers (including boxed 64-bit integers), floats, strings, arrays, tables, functions, userdata, and fibers.

```c
elara_Value nil = elara_val_nil();
elara_Value flag = elara_val_bool(true);
elara_Value count = elara_val_int(state, 42);
elara_Value pi = elara_val_float(3.5);
elara_Value text = elara_val_string(state, "hello", 5);

bool ok = false;
int64_t parsed = elara_to_int(state, count, &ok);
size_t length = 0;
const char* bytes = elara_to_string(state, text, &length);
```

Containers use array and table helpers. Table keys must be valid runtime keys; invalid keys or wrong types return an `elara_Status` error.

```c
elara_Value array = elara_new_array(state, 4);
elara_array_push(state, array, count);
uint32_t len = elara_array_len(state, array);
elara_Value item = elara_val_nil();
elara_array_get(state, array, 0, &item);

elara_Value table = elara_new_table(state);
elara_Value key = elara_val_string(state, "answer", 6);
elara_table_set(state, table, key, count);
elara_Value stored = elara_val_nil();
elara_table_get(state, table, key, &stored);
```

Type helpers include `elara_type_name`, `elara_is_nil`, `elara_is_bool`, `elara_is_int`, `elara_is_float`, `elara_is_number`, `elara_is_string`, `elara_is_array`, `elara_is_table`, `elara_is_struct`, `elara_is_enum`, `elara_is_tuple`, `elara_is_function`, `elara_is_fiber`, and `elara_is_userdata`. `elara_to_string` returns a pointer valid until the next allocation or collection; copy bytes if they must outlive that window.

## Native Functions and CallContext

Register native functions as `elara_NativeFn` callbacks. Arguments are 0-based through `elara_argc`, `elara_arg`, and `elara_context_userdata`; set the return value with `elara_return`. Errors are reported with `elara_set_error` plus an error status.

```c
static elara_Status host_add(elara_State* state, elara_CallContext* ctx) {
    if (elara_argc(ctx) != 2) {
        elara_Value message = elara_val_string(state, "add expects 2 arguments", 24);
        elara_set_error(state, message);
        return ELARA_ERR_TYPE;
    }
    bool left_ok = false;
    bool right_ok = false;
    int64_t left = elara_to_int(state, elara_arg(ctx, 0), &left_ok);
    int64_t right = elara_to_int(state, elara_arg(ctx, 1), &right_ok);
    if (!left_ok || !right_ok) {
        return ELARA_ERR_TYPE;
    }
    elara_return(ctx, elara_val_int(state, left + right));
    return ELARA_OK;
}

elara_Value native = elara_val_native_fn(state, host_add, NULL);
```

Native callbacks may call back into the engine through `elara_eval`, `elara_call`, and `elara_resume`. The VM preserves roots, module cache entries, and frame state across reentrant callbacks. A script cannot yield across a C callback boundary; attempting it returns a runtime error.

## Userdata, Finalizers and Trace

`elara_new_userdata` allocates typed host payloads described by `elara_UserdataDesc`. `type_name` is a host-owned string, `type_tag` identifies the type, `finalize` runs once before the heap releases the object, and `trace` lets the host mark child values during GC using `elara_gc_mark`.

```c
static void token_finalize(elara_State* state, void* data, size_t size) {
    (void)state;
    (void)data;
    (void)size;
}

static void token_trace(elara_State* state, void* data) {
    elara_Token* token = (elara_Token*)data;
    elara_gc_mark(state, token->child);
}

elara_UserdataDesc desc = {
    "HostToken",
    0x51u,
    token_finalize,
    token_trace,
};
elara_Value token = elara_val_nil();
elara_Token* payload =
    (elara_Token*)elara_new_userdata(state, sizeof(elara_Token), &desc, &token);
void* checked = elara_check_userdata(state, token, 0x51u);
void* raw = elara_userdata(state, token);
```

`elara_check_userdata` validates the tag and returns the payload or null; `elara_userdata` returns the payload without tag validation. Payloads remain owned by the state and must not be freed by the host.

## GC Roots and Limits

Values held only in C locals are invisible to the collector. Push them with `elara_gc_push_root` and release them with `elara_gc_pop_roots`. `elara_gc_collect`, `elara_gc_step`, `elara_set_pause_budget`, and `elara_get_pause_budget` control collection.

```c
elara_gc_push_root(state, table);
elara_gc_collect(state);
/* table is still alive */
elara_gc_pop_roots(state, 1);
```

Host allocations can also be rooted in native function descriptors. The engine includes active frames, open upvalues, module cache values, errors, fibers, userdata children, and host roots when marking; barrier writes protect values stored in black containers.

## Evaluation, Calls and Fibers

`elara_eval` compiles and runs a source chunk, returning its exports table. `elara_call` invokes a function or closure with explicit arguments. `elara_resume` resumes a suspended fiber value; `elara_current_fiber` returns the active fiber handle.

```c
elara_Value exports = elara_val_nil();
elara_Status status = elara_eval(
    state,
    "host_module",
    "export fn compute(a: int) -> int { return a + 4 }\n",
    &exports
);
elara_Value compute_key = elara_val_string(state, "compute", 7);
elara_Value compute = elara_val_nil();
elara_table_get(state, exports, compute_key, &compute);

elara_Value argument = elara_val_int(state, 8);
elara_Value result = elara_val_nil();
status = elara_call(state, compute, &argument, 1, &result);
```

`elara_compile_to_bytecode`, `elara_free_buffer`, and `elara_load_bytecode` produce and load `.elac` containers. A loaded module closure is callable with `elara_call` and returns its exports table.

## Errors and Trace Inspection

Every fallible call returns an `elara_Status`. On failure, inspect `elara_last_error` and `elara_last_status`; `elara_get_trace` fills `elara_TraceEntry` frames with source names, function names, line numbers, program counters, and native markers.

```c
if (status != ELARA_OK) {
    fprintf(stderr, "Elara error (%d): %s\n", (int)status, elara_last_error(state));
    elara_TraceEntry entries[16];
    uint16_t count = elara_get_trace(state, entries, 16);
    for (uint16_t i = 0; i < count; ++i) {
        fprintf(stderr, "  at %s (%s:%u)\n",
                entries[i].fn_name ? entries[i].fn_name : "?",
                entries[i].source_name ? entries[i].source_name : "?",
                entries[i].line);
    }
}
```

## Modules and Native Registration

Hosts can add search directories with `elara_add_module_search_dir`, set an entry anchor with `elara_set_module_anchor`, and install a module loader callback with `elara_set_module_loader`. A loader returns either source bytes or verified `.elac` bytes through its output parameters.

```c
elara_add_module_search_dir(state, "libs");
elara_set_module_anchor(state, "scripts");

elara_register_native_module(state, "host_api", host_open_module, host_ud);
elara_set_module_loader(state, host_loader, loader_ud);
```

A registered native module is an `elara_NativeModuleOpenFn` that fills an exports table. It loads regardless of `ELARA_CAP_NATIVE`, so hosts can expose trusted functionality even in restricted states. Native `.so` libraries are loaded from search directories only when the native capability is enabled; each library exports:

```c
elara_Status elara_open_lib(elara_State* state, elara_Value* out_exports) {
    elara_Value table = elara_new_table(state);
    /* populate table with native functions, constants, and nested tables */
    *out_exports = table;
    return ELARA_OK;
}
```

`elara_set_args` sets the frozen `sys.args` array. Module resolution checks the cache, intrinsic modules, host native registry, host loader, then search directories. Intrinsic module names cannot be replaced by host or library modules.

## Debug Hooks, Profiler and DAP

`elara_set_hook` installs a debug callback with a mask of `ELARA_HOOK_CALL`, `ELARA_HOOK_RET`, `ELARA_HOOK_LINE`, and `ELARA_HOOK_COUNT`; the count interval controls instruction-count events. `elara_debug_get_frame` inspects a frame, while `elara_debug_get_local` and `elara_debug_set_local` access registers. `elara_set_profiler` toggles profiler collection, and `elara_get_dap_snapshot` returns a JSON snapshot for debugger integration.

```c
static void on_debug(elara_State* state, const elara_DebugEvent* event, void* ud) {
    (void)state;
    (void)ud;
    if (event->event == ELARA_HOOK_LINE) {
        fprintf(stderr, "line %u in %s\n", event->line, event->fn_name);
    }
}

elara_set_hook(state, on_debug, NULL, ELARA_HOOK_LINE | ELARA_HOOK_CALL, 0);
elara_set_profiler(state, true);
```

The hook callback runs synchronously on the executing state; keep it fast and avoid long-lived borrowed values. Tracing and debug frames respect tail-call elision and report native frames through `is_native`.

## Reentrancy and Boundary Rules

Calls made from a native callback share the active state. Reentrant `elara_eval`, `elara_call`, and `elara_resume` preserve pending errors and roots. Limit changes propagate back to the active VM. Reading or writing a script value across a callback boundary must obey the same type checks as script code, and a yield that would cross the C boundary is rejected instead of leaking a suspended frame.

Hosts own their I/O, sockets, processes, and sandbox policy. The core exposes only the language runtime, standard intrinsic modules, CLI, bytecode toolchain, C API, and documentation; domain-specific services belong in host native modules or libraries.
