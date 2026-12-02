#include "elara.h"

#include <stdint.h>
#include <stdio.h>
#include <string.h>

#define HOST_TOKEN_TAG 0x51u
#define HOST_GAS_LIMIT 1000000u
#define HOST_MEM_LIMIT (8u * 1024u * 1024u)

static int finalizer_runs = 0;

static int fail(const char* message) {
    fprintf(stderr, "C FFI demo failed: %s\n", message);
    return 1;
}

static void finalize_token(elara_State* S, void* data, size_t size) {
    (void)S;
    (void)size;
    if (data != NULL) {
        finalizer_runs += 1;
    }
}

static elara_Status type_error(elara_State* S, const char* message) {
    elara_Value error = elara_val_string(S, message, strlen(message));
    elara_set_error(S, error);
    return ELARA_ERR_TYPE;
}

static elara_Status host_add(elara_State* S, elara_CallContext* ctx) {
    if (elara_argc(ctx) != 2) {
        return type_error(S, "add expects 2 arguments");
    }
    bool left_ok = false;
    bool right_ok = false;
    elara_Value left_value = elara_arg(ctx, 0);
    elara_Value right_value = elara_arg(ctx, 1);
    int64_t left = elara_to_int(S, left_value, &left_ok);
    int64_t right = elara_to_int(S, right_value, &right_ok);
    if (!left_ok || !right_ok) {
        return type_error(S, "add expects ints");
    }
    elara_return(ctx, elara_val_int(S, left + right));
    return ELARA_OK;
}

static elara_Status host_make_token(elara_State* S, elara_CallContext* ctx) {
    if (elara_argc(ctx) != 0) {
        return type_error(S, "make_token expects 0 arguments");
    }
    elara_UserdataDesc desc = { "HostToken", HOST_TOKEN_TAG, finalize_token, NULL };
    elara_Value token = elara_val_nil();
    int* payload = (int*)elara_new_userdata(S, sizeof(int), &desc, &token);
    if (payload == NULL) {
        return ELARA_ERR_OOM;
    }
    *payload = 7;
    elara_return(ctx, token);
    return ELARA_OK;
}

static elara_Status host_open(elara_State* S, void* ud, elara_Value* out_exports) {
    (void)ud;
    elara_Value table = elara_new_table(S);
    elara_Value add_key = elara_val_string(S, "add", 3);
    elara_Value add_fn = elara_val_native_fn(S, host_add, NULL);
    elara_Value token_key = elara_val_string(S, "make_token", 10);
    elara_Value token_fn = elara_val_native_fn(S, host_make_token, NULL);
    if (elara_table_set(S, table, add_key, add_fn) != ELARA_OK) {
        return ELARA_ERR_RUNTIME;
    }
    if (elara_table_set(S, table, token_key, token_fn) != ELARA_OK) {
        return ELARA_ERR_RUNTIME;
    }
    *out_exports = table;
    return ELARA_OK;
}

static int check_table_value(elara_State* S, elara_Value exports, const char* name,
                             elara_Value* out_value) {
    elara_Value key = elara_val_string(S, name, strlen(name));
    if (elara_table_get(S, exports, key, out_value) != ELARA_OK) {
        return 0;
    }
    return 1;
}

int main(void) {
    if (elara_abi_version() != ELARA_API_VERSION) {
        return fail("ABI version mismatch");
    }
    elara_Config config = elara_default_config();
    config.gas_limit = HOST_GAS_LIMIT;
    config.mem_limit_bytes = HOST_MEM_LIMIT;
    elara_State* S = elara_open_with_config(&config);
    if (S == NULL) {
        return fail("open failed");
    }
    elara_register_native_module(S, "host", host_open, NULL);

    const char* source =
        "import \"host\" as host\n"
        "assert(host.add(2, 3) == 5)\n"
        "export fn compute(a: int) -> int { return host.add(a, 7) }\n"
        "export fn make_token() { return host.make_token() }\n";
    elara_Value exports = elara_val_nil();
    elara_Status status = elara_eval(S, "host_demo", source, &exports);
    if (status != ELARA_OK) {
        fprintf(stderr, "eval failed: %s\n", elara_last_error(S));
        elara_close(S);
        return 1;
    }
    if (!elara_is_table(S, exports)) {
        elara_close(S);
        return fail("eval result is not a table");
    }

    elara_Value compute = elara_val_nil();
    if (!check_table_value(S, exports, "compute", &compute) || !elara_is_function(S, compute)) {
        elara_close(S);
        return fail("missing compute export");
    }
    elara_Value argument = elara_val_int(S, 8);
    elara_Value computed = elara_val_nil();
    status = elara_call(S, compute, &argument, 1, &computed);
    bool sum_ok = false;
    int64_t sum = elara_to_int(S, computed, &sum_ok);
    if (status != ELARA_OK || !sum_ok || sum != 15) {
        elara_close(S);
        return fail("compute export returned wrong value");
    }

    elara_Value make_token = elara_val_nil();
    if (!check_table_value(S, exports, "make_token", &make_token)
        || !elara_is_function(S, make_token)) {
        elara_close(S);
        return fail("missing make_token export");
    }
    elara_Value token = elara_val_nil();
    status = elara_call(S, make_token, NULL, 0, &token);
    if (status != ELARA_OK || !elara_is_userdata(S, token)) {
        elara_close(S);
        return fail("make_token export failed");
    }
    int* payload = (int*)elara_check_userdata(S, token, HOST_TOKEN_TAG);
    if (payload == NULL || *payload != 7) {
        elara_close(S);
        return fail("userdata payload mismatch");
    }

    elara_gc_push_root(S, token);
    elara_gc_collect(S);
    if (finalizer_runs != 0) {
        elara_close(S);
        return fail("rooted userdata was finalized");
    }
    if (elara_check_userdata(S, token, HOST_TOKEN_TAG) == NULL) {
        elara_close(S);
        return fail("rooted userdata disappeared");
    }
    elara_gc_pop_roots(S, 1);
    elara_gc_collect(S);
    if (finalizer_runs != 1) {
        elara_close(S);
        return fail("userdata finalizer did not run");
    }

    if (elara_get_gas_remaining(S) >= HOST_GAS_LIMIT) {
        elara_close(S);
        return fail("gas limit was not enforced");
    }
    size_t allocated = elara_get_bytes_allocated(S);
    if (allocated == 0 || allocated > HOST_MEM_LIMIT) {
        elara_close(S);
        return fail("memory limit accounting failed");
    }

    elara_close(S);
    puts("C99 FFI host demo passed");
    return 0;
}
