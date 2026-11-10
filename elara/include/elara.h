#ifndef ELARA_H
#define ELARA_H

#include <stdint.h>
#include <stddef.h>
#include <stdbool.h>

#define ELARA_API_VERSION 1u
#ifdef __cplusplus
extern "C" {
#endif

typedef struct elara_State       elara_State;
typedef struct elara_CallContext elara_CallContext;
typedef uint64_t                 elara_Value;

typedef enum elara_Status {
    ELARA_OK          = 0,
    ELARA_YIELD       = 1,
    ELARA_ERR_SYNTAX  = 2,
    ELARA_ERR_RUNTIME = 3,
    ELARA_ERR_OOM     = 4,
    ELARA_ERR_GAS     = 5,
    ELARA_ERR_VERIFY  = 6,
    ELARA_ERR_MODULE  = 7,
    ELARA_ERR_TYPE    = 8
} elara_Status;

#define ELARA_CAP_MATH    (1u << 0)
#define ELARA_CAP_STRING  (1u << 1)
#define ELARA_CAP_TABLE   (1u << 2)  /* array and table modules */
#define ELARA_CAP_BIT     (1u << 3)
#define ELARA_CAP_SYS_ENV (1u << 4)
#define ELARA_CAP_STDIO   (1u << 5)
#define ELARA_CAP_NATIVE  (1u << 6)
#define ELARA_CAP_SAFE_DEFAULT (ELARA_CAP_MATH | ELARA_CAP_STRING | ELARA_CAP_TABLE | ELARA_CAP_BIT)
#define ELARA_CAP_ALL     (0xFFFFFFFFu)

typedef void* (*elara_Alloc)(void* ud, void* ptr, size_t old_size, size_t new_size);
typedef elara_Status (*elara_NativeFn)(elara_State* S, elara_CallContext* ctx);
typedef void (*elara_Finalizer)(elara_State* S, void* data, size_t size);
typedef void (*elara_TraceFn)(elara_State* S, void* data);
typedef elara_Status (*elara_ModuleLoaderFn)(
    elara_State* S, const char* specifier, const uint8_t** out_bytes,
    size_t* out_len, bool* out_is_bytecode, void* ud);
typedef elara_Status (*elara_NativeModuleOpenFn)(
    elara_State* S, void* ud, elara_Value* out_exports);

typedef struct elara_UserdataDesc {
    const char*     type_name;
    uint32_t        type_tag;
    elara_Finalizer finalize;   /* nullable */
    elara_TraceFn   trace;      /* nullable; call elara_gc_mark for children */
} elara_UserdataDesc;

typedef struct elara_Config {
    elara_Alloc  alloc_fn;       /* NULL = default C allocator (malloc/realloc/free) */
    void*        alloc_ud;
    size_t       mem_limit_bytes;/* 0 = unlimited */
    uint64_t     gas_limit;      /* 0 = unlimited */
    uint32_t     pause_budget_us;/* default 500 */
    uint32_t     capabilities;   /* ELARA_CAP_* bitmask */
    uint64_t     hash_seed;      /* FNV-1a/Robin Hood seed */
} elara_Config;

typedef struct elara_DebugEvent {
    uint32_t    event;        /* ELARA_HOOK_* */
    const char* source_name;
    const char* fn_name;
    uint32_t    line;
    uint32_t    frame_depth;
    uint32_t    pc_offset;
} elara_DebugEvent;

typedef struct elara_FrameInfo {
    const char* source_name;
    uint32_t    line;
    uint16_t    num_params;
    uint16_t    num_locals;
    uint8_t     is_tail_call;
    uint8_t     is_native;
} elara_FrameInfo;

typedef struct elara_TraceEntry {
    const char* source_name;
    const char* fn_name;
    uint32_t    line;
    uint32_t    pc;
    uint8_t     is_native;
    uint8_t     omitted_tail_calls;
} elara_TraceEntry;

#define ELARA_HOOK_CALL  (1u << 0)
#define ELARA_HOOK_RET   (1u << 1)
#define ELARA_HOOK_LINE  (1u << 2)
#define ELARA_HOOK_COUNT (1u << 3)

typedef void (*elara_HookFn)(elara_State* S, const elara_DebugEvent* ev, void* ud);

/* Lifecycle & config */
uint32_t     elara_abi_version(void);
const char*  elara_version(void);                 /* "Elara 1.0.0" */
elara_Config elara_default_config(void);
elara_State* elara_open(void);
elara_State* elara_open_with_config(const elara_Config* cfg);
void         elara_close(elara_State* S);

/* Limits, GC & roots */
void         elara_set_gas_limit(elara_State* S, uint64_t gas);
uint64_t     elara_get_gas_remaining(const elara_State* S);
void         elara_set_mem_limit(elara_State* S, size_t max_bytes);
size_t       elara_get_bytes_allocated(const elara_State* S);
void         elara_gc_collect(elara_State* S);
bool         elara_gc_step(elara_State* S, uint32_t budget_us);
void         elara_set_pause_budget(elara_State* S, uint32_t us);
uint32_t     elara_get_pause_budget(const elara_State* S);
void         elara_gc_push_root(elara_State* S, elara_Value v);
void         elara_gc_pop_roots(elara_State* S, size_t count);
void         elara_gc_mark(elara_State* S, elara_Value v); /* only inside trace callbacks */

/* Compilation & execution */
elara_Status elara_compile_to_bytecode(elara_State* S, const char* name, const char* source,
                                       uint8_t** out_buf, size_t* out_len);
void         elara_free_buffer(elara_State* S, uint8_t* buf, size_t len);
elara_Status elara_load_bytecode(elara_State* S, const uint8_t* buf, size_t len,
                                 elara_Value* out_closure);
elara_Status elara_eval(elara_State* S, const char* name, const char* source,
                        elara_Value* out_result);
elara_Status elara_call(elara_State* S, elara_Value callable, const elara_Value* args,
                        uint16_t num_args, elara_Value* out_result);
elara_Status elara_resume(elara_State* S, elara_Value fiber, const elara_Value* args,
                          uint16_t num_args, elara_Value* out_result);
elara_Value  elara_current_fiber(elara_State* S);

/* Native function CallContext (0-based) */
uint16_t     elara_argc(const elara_CallContext* ctx);
elara_Value  elara_arg(const elara_CallContext* ctx, uint16_t index);
void         elara_return(elara_CallContext* ctx, elara_Value val);
void*        elara_context_userdata(const elara_CallContext* ctx);
void         elara_set_error(elara_State* S, elara_Value err);

/* Values */
elara_Value  elara_val_nil(void);
elara_Value  elara_val_bool(bool b);
elara_Value  elara_val_int(elara_State* S, int64_t i);
elara_Value  elara_val_float(double d);
elara_Value  elara_val_string(elara_State* S, const char* str, size_t len);
elara_Value  elara_val_native_fn(elara_State* S, elara_NativeFn fn, void* userdata);
elara_Value  elara_new_array(elara_State* S, uint32_t capacity_hint);
elara_Status elara_array_push(elara_State* S, elara_Value array, elara_Value val);
uint32_t     elara_array_len(elara_State* S, elara_Value array);
elara_Status elara_array_get(elara_State* S, elara_Value array, uint32_t index,
                             elara_Value* out_val);
elara_Value  elara_new_table(elara_State* S);
elara_Status elara_table_set(elara_State* S, elara_Value table, elara_Value key, elara_Value val);
elara_Status elara_table_get(elara_State* S, elara_Value table, elara_Value key, elara_Value* out_val);

/* Type inspection & conversions */
const char*  elara_type_name(elara_State* S, elara_Value v);
bool         elara_is_nil(elara_Value v);
bool         elara_is_bool(elara_Value v);
bool         elara_is_int(elara_Value v);
bool         elara_is_float(elara_Value v);
bool         elara_is_number(elara_Value v);
bool         elara_is_string(elara_Value v);
bool         elara_is_array(elara_State* S, elara_Value v);
bool         elara_is_table(elara_State* S, elara_Value v);
bool         elara_is_struct(elara_State* S, elara_Value v);
bool         elara_is_enum(elara_State* S, elara_Value v);
bool         elara_is_tuple(elara_State* S, elara_Value v);
bool         elara_is_function(elara_State* S, elara_Value v);
bool         elara_is_fiber(elara_State* S, elara_Value v);
bool         elara_is_userdata(elara_State* S, elara_Value v);
bool         elara_get_bool(elara_Value v);
int64_t      elara_to_int(elara_State* S, elara_Value v, bool* ok);
double       elara_to_float(elara_State* S, elara_Value v, bool* ok);
const char*  elara_to_string(elara_State* S, elara_Value v, size_t* out_len); /* valid until next state allocation/GC; copy if kept */

/* Userdata */
void*        elara_new_userdata(elara_State* S, size_t size, const elara_UserdataDesc* desc,
                                elara_Value* out_val);
void*        elara_check_userdata(elara_State* S, elara_Value v, uint32_t expected_type_tag);
void*        elara_userdata(elara_State* S, elara_Value v);

/* Errors */
const char*  elara_last_error(const elara_State* S);
elara_Status elara_last_status(const elara_State* S);
uint16_t     elara_get_trace(elara_State* S, elara_TraceEntry* out, uint16_t capacity);

/* Modules, search path & native modules */
void         elara_set_module_loader(elara_State* S, elara_ModuleLoaderFn loader, void* ud);
elara_Status elara_add_module_search_dir(elara_State* S, const char* dir);
void         elara_set_module_anchor(elara_State* S, const char* dir);
void         elara_register_native_module(elara_State* S, const char* name,
                                          elara_NativeModuleOpenFn open, void* ud);
void         elara_set_args(elara_State* S, int argc, char** argv);

/* Debug & profiler */
void         elara_set_hook(elara_State* S, elara_HookFn fn, void* ud, uint32_t mask,
                            uint32_t count_interval);
bool         elara_debug_get_frame(const elara_State* S, uint32_t depth, elara_FrameInfo* out_info);
bool         elara_debug_get_local(const elara_State* S, uint32_t depth, uint16_t reg_idx,
                                   elara_Value* out_val);
bool         elara_debug_set_local(elara_State* S, uint32_t depth, uint16_t reg_idx, elara_Value val);
void         elara_set_profiler(elara_State* S, bool enabled);
elara_Status elara_get_dap_snapshot(elara_State* S, uint8_t** out_buf, size_t* out_len);

#ifdef __cplusplus
}
#endif
#endif /* ELARA_H */
