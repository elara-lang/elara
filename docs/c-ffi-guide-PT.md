# Guia C FFI do Elara

A API C em `elara/include/elara.h` permite que hosts C99 e C++ embutam Elara por meio de um handle de estado opaco, manipulação direta de valores, callbacks nativos, userdata tipado e módulos. A API é versionada por `ELARA_API_VERSION` e `elara_abi_version()`.

## Pré-requisitos e Linkagem

Inclua `elara.h` de `elara/include` ou do diretório de includes instalado. O header é compatível com C99 e protegido para C++.

```bash
cc -std=c99 -Wall -Wextra -Werror -Ielara/include host.c target/release/libelara.a -lm -lpthread -ldl -o host
cc -std=c99 -Wall -Wextra -Werror -Ielara/include host.c -Ltarget/release -lealara -Wl,-rpath,target/release -o host
cc -shared -fPIC -Ielara/include native_lib.c -o native_lib.so
```

No Linux, o arquivo estático exige `-lm -lpthread -ldl` ao linkar. Hosts que carregam módulos nativos `.so` devem exportar símbolos `elara_*` (`-Wl,--export-dynamic`) ou linkar a biblioteca compartilhada. Verifique a ABI na inicialização:

```c
#include "elara.h"

if (elara_abi_version() != ELARA_API_VERSION) {
    fprintf(stderr, "Elara ABI version mismatch\n");
    return 1;
}
```

Convenções de descoberta do host procuram um prefixo instalado em `ELARA_PREFIX` (ou `/usr/local` quando contém `include/elara.h` e `lib/libelara.*`), depois um checkout irmão em `ELARA_ROOT` ou `../elara` com `elara/include/elara.h`, `target/release/libelara.a` e `target/release/libelara.so`.

## Configuração e Ciclo de Vida

`elara_default_config()` retorna uma configuração com alocador padrão, gás e memória ilimitados, orçamento de pausa em microssegundos, máscara padrão embutida de capacidades e semente de hash determinística. Sobrescreva apenas os campos necessários ao host.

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

`elara_open()` usa a configuração padrão. `elara_close` libera o heap, cache de módulos, handlers do host e handles retidos de bibliotecas nativas. Limites podem ser alterados com `elara_set_gas_limit`, `elara_get_gas_remaining`, `elara_set_mem_limit` e `elara_get_bytes_allocated`.

Bits de capacidade são `ELARA_CAP_MATH`, `ELARA_CAP_STRING`, `ELARA_CAP_TABLE`, `ELARA_CAP_BIT`, `ELARA_CAP_SYS_ENV`, `ELARA_CAP_STDIO` e `ELARA_CAP_NATIVE`. `ELARA_CAP_SAFE_DEFAULT` inclui math, string, table e bit; `ELARA_CAP_ALL` habilita todos os módulos e recursos do host. Módulos fiber e gc estão sempre disponíveis.

## Valores e Contêineres

Valores são handles opacos `elara_Value`. Construtores e inspetores cobrem nil, booleanos, inteiros (incluindo inteiros de 64 bits boxeados), floats, strings, arrays, tabelas, funções, userdata e fibras.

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

Contêineres usam helpers de array e tabela. Chaves de tabela devem ser chaves válidas de runtime; chaves inválidas ou tipos errados retornam erro `elara_Status`.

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

Helpers de tipo incluem `elara_type_name`, `elara_is_nil`, `elara_is_bool`, `elara_is_int`, `elara_is_float`, `elara_is_number`, `elara_is_string`, `elara_is_array`, `elara_is_table`, `elara_is_struct`, `elara_is_enum`, `elara_is_tuple`, `elara_is_function`, `elara_is_fiber` e `elara_is_userdata`. `elara_to_string` retorna um ponteiro válido até a próxima alocação ou coleta; copie bytes se precisarem sobreviver a essa janela.

## Funções Nativas e CallContext

Registre funções nativas como callbacks `elara_NativeFn`. Argumentos são base 0 via `elara_argc`, `elara_arg` e `elara_context_userdata`; defina o retorno com `elara_return`. Erros são reportados com `elara_set_error` e um status de erro.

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

Callbacks nativos podem chamar de volta o engine via `elara_eval`, `elara_call` e `elara_resume`. A VM preserva raízes, entradas do cache de módulos e estado de quadros em callbacks reentrantes. Um script não pode fazer yield através de uma fronteira C; a tentativa retorna erro de runtime.

## Userdata, Finalizadores e Trace

`elara_new_userdata` aloca payloads tipados descritos por `elara_UserdataDesc`. `type_name` é uma string do host, `type_tag` identifica o tipo, `finalize` executa uma vez antes do heap liberar o objeto e `trace` permite ao host marcar valores filhos durante o GC com `elara_gc_mark`.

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

`elara_check_userdata` valida a tag e retorna o payload ou null; `elara_userdata` retorna o payload sem validar tag. Payloads pertencem ao estado e não devem ser liberados pelo host.

## Raízes GC e Limites

Valores mantidos apenas em locais C são invisíveis ao coletor. Empilhe-os com `elara_gc_push_root` e libere-os com `elara_gc_pop_roots`. `elara_gc_collect`, `elara_gc_step`, `elara_set_pause_budget` e `elara_get_pause_budget` controlam a coleta.

```c
elara_gc_push_root(state, table);
elara_gc_collect(state);
/* table is still alive */
elara_gc_pop_roots(state, 1);
```

Alocações do host também podem ser enraizadas em descritores de funções nativas. O engine inclui quadros ativos, upvalues abertos, valores do cache de módulos, erros, fibras, filhos de userdata e raízes do host na marcação; barreiras de escrita protegem valores em contêineres pretos.

## Avaliação, Chamadas e Fibras

`elara_eval` compila e executa um chunk-fonte, retornando sua tabela de exports. `elara_call` invoca uma função ou closure com argumentos explícitos. `elara_resume` retoma um valor de fibra suspenso; `elara_current_fiber` retorna o handle da fibra ativa.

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

`elara_compile_to_bytecode`, `elara_free_buffer` e `elara_load_bytecode` produzem e carregam contêineres `.elac`. Uma closure de módulo carregada é chamável com `elara_call` e retorna sua tabela de exports.

## Erros e Inspeção de Trace

Toda chamada falível retorna um `elara_Status`. Em falha, inspecione `elara_last_error` e `elara_last_status`; `elara_get_trace` preenche quadros `elara_TraceEntry` com nomes de fonte, funções, linhas, contadores de programa e marcadores nativos.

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

## Módulos e Registro Nativo

Hosts podem adicionar diretórios de busca com `elara_add_module_search_dir`, definir uma âncora de entrada com `elara_set_module_anchor` e instalar um callback loader com `elara_set_module_loader`. O loader retorna bytes de fonte ou bytes `.elac` verificados por seus parâmetros de saída.

```c
elara_add_module_search_dir(state, "libs");
elara_set_module_anchor(state, "scripts");

elara_register_native_module(state, "host_api", host_open_module, host_ud);
elara_set_module_loader(state, host_loader, loader_ud);
```

Um módulo nativo registrado é um `elara_NativeModuleOpenFn` que preenche uma tabela de exports. Ele carrega independentemente de `ELARA_CAP_NATIVE`, permitindo ao host expor recursos confiáveis mesmo em estados restritos. Bibliotecas nativas `.so` são carregadas dos diretórios de busca apenas quando a capacidade nativa está habilitada; cada biblioteca exporta:

```c
elara_Status elara_open_lib(elara_State* state, elara_Value* out_exports) {
    elara_Value table = elara_new_table(state);
    /* populate table with native functions, constants, and nested tables */
    *out_exports = table;
    return ELARA_OK;
}
```

`elara_set_args` define o array congelado `sys.args`. A resolução de módulos consulta cache, módulos intrínsecos, registro nativo do host, loader do host e diretórios de busca. Nomes de módulos intrínsecos não podem ser substituídos por módulos do host ou de bibliotecas.

## Hooks de Debug, Profiler e DAP

`elara_set_hook` instala um callback de debug com máscara de `ELARA_HOOK_CALL`, `ELARA_HOOK_RET`, `ELARA_HOOK_LINE` e `ELARA_HOOK_COUNT`; o intervalo de contagem controla eventos de contagem de instruções. `elara_debug_get_frame` inspeciona um quadro, enquanto `elara_debug_get_local` e `elara_debug_set_local` acessam registradores. `elara_set_profiler` alterna a coleta do profiler e `elara_get_dap_snapshot` retorna um snapshot JSON para integração com depuradores.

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

O callback executa sincronamente no estado em execução; mantenha-o rápido e evite valores emprestados de vida longa. Tracing e quadros de debug respeitam a elisão de tail calls e reportam quadros nativos via `is_native`.

## Reentrância e Regras de Fronteira

Chamadas feitas a partir de um callback nativo compartilham o estado ativo. `elara_eval`, `elara_call` e `elara_resume` reentrantes preservam erros pendentes e raízes. Mudanças de limite propagam de volta à VM ativa. Ler ou escrever valores de script através de uma fronteira de callback deve obedecer às mesmas checagens de tipo do código de script, e um yield que cruzaria a fronteira C é rejeitado em vez de vazar um quadro suspenso.

Hosts são responsáveis por sua E/S, sockets, processos e política de sandbox. O core expõe apenas o runtime da linguagem, módulos intrínsecos padrão, CLI, toolchain de bytecode, API C e documentação; serviços de domínio pertencem a módulos nativos ou bibliotecas do host.
