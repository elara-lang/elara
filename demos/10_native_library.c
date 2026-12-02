#include "elara.h"

#include <stdio.h>
#include <string.h>

static elara_Status demo_greet(elara_State* S, elara_CallContext* ctx) {
    if (elara_argc(ctx) != 1) {
        const char* message = "greet expects 1 argument";
        elara_Value error = elara_val_string(S, message, strlen(message));
        elara_set_error(S, error);
        return ELARA_ERR_TYPE;
    }
    elara_Value name = elara_arg(ctx, 0);
    if (!elara_is_string(name)) {
        const char* message = "greet expects a string";
        elara_Value error = elara_val_string(S, message, strlen(message));
        elara_set_error(S, error);
        return ELARA_ERR_TYPE;
    }
    size_t length = 0;
    const char* text = elara_to_string(S, name, &length);
    char buffer[128];
    int written = snprintf(buffer, sizeof(buffer), "hello, %.*s", (int)length, text);
    if (written < 0) {
        return ELARA_ERR_RUNTIME;
    }
    if ((size_t)written >= sizeof(buffer)) {
        written = (int)(sizeof(buffer) - 1);
    }
    elara_Value result = elara_val_string(S, buffer, (size_t)written);
    elara_return(ctx, result);
    return ELARA_OK;
}

elara_Status elara_open_lib(elara_State* S, elara_Value* out_exports) {
    elara_Value table = elara_new_table(S);
    elara_Value value_key = elara_val_string(S, "VALUE", 5);
    elara_Value value = elara_val_int(S, 42);
    elara_Value greet_key = elara_val_string(S, "greet", 5);
    elara_Value greet = elara_val_native_fn(S, demo_greet, NULL);
    if (elara_table_set(S, table, value_key, value) != ELARA_OK) {
        return ELARA_ERR_RUNTIME;
    }
    if (elara_table_set(S, table, greet_key, greet) != ELARA_OK) {
        return ELARA_ERR_RUNTIME;
    }
    *out_exports = table;
    return ELARA_OK;
}
