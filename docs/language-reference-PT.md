# Referência da Linguagem Elara

Elara é uma linguagem de script com escopo léxico e tipagem gradual, compilada para bytecode de registradores. Esta referência resume sintaxe, semântica de runtime, módulos, biblioteca padrão e ferramentas de linha de comando.

## Estrutura Léxica

Arquivos-fonte são UTF-8. O lexer ignora espaços em branco, comentários de linha `//` e blocos de comentário aninhados `/* ... */`. Identificadores começam com letra ou sublinhado e continuam com letras, dígitos ou sublinhados. Literais numéricos suportam decimal, hexadecimal `0x`, octal `0o`, binário `0b`, sublinhados, floats e expoentes.

Strings têm três formas: aspas duplas com escapes e interpolação `{expr}`, aspas triplas multilinha com interpolação e aspas simples cruas. Escapes incluem `\n`, `\r`, `\t`, `\0`, `\\`, `\"`, `\{`, `\}`, `\xHH` e `\u{...}`.

### Palavras-chave

As 29 palavras-chave são:

```text
and as break const continue defer else enum export false fn for if import in
let loop match nil not or return self struct true type var while yield
```

### Operadores

Operadores e pontuação incluem:

```text
+  -  *  /  %  **  &  |  ^  <<  >>
== != < <= > >= and or not ?? ?: in #
=  += -= *= /= %= **= &= |= ^= <<= >>=
.. ..= ... -> : ; , . ( ) [ ] { }
```

A precedência segue aritmética convencional, bitwise, comparação, curto-circuito lógico `and`/`or` e coalescência nula `??`. `not` é unário; `#` retorna comprimento de array/tabela/string; `in` testa pertencimento; `?:` é expressão condicional.

## Tipos e Declarações

Anotações de tipo são opcionais. Ligações e parâmetros sem anotação têm tipo `any`. Nomes de tipos embutidos são `any`, `nil`, `bool`, `int`, `float`, `string`, `array`, `table`, `tuple`, `function`, `fiber` e `userdata`.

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

Structs e enums são tipos nominais. A sintaxe de literal de struct é `Point { x: 1, y: 2 }`; variantes de enum são construídas como `Shape.Circle(4)` ou `Shape.Empty`. Métodos são declarados com `fn Type:name(...)`, recebem `self` imutável implícito e são chamados com `object:name(...)`.

Anotações opcionais são checadas gradualmente. Falhas reportam erros de tipo; `any` é compatível com todos os tipos. Valores de tupla usam `(a, b)` e `(a,)`; parênteses em torno de uma única expressão sem vírgula são agrupamento.

## Ligações e Desestruturação

`let` introduz ligações imutáveis, `var` introduz ligações mutáveis e `const` é constante de compilação dobrada sem slot em runtime. Atribuir a `let` ou `const` é erro de sintaxe. Desestruturação suporta tuplas, arrays, structs, enums, curingas e padrões alternativos.

```elara
let (left, right) = (10, 20)
let [first, second, ..rest] = [1, 2, 3, 4]
let Point { x, y } = Point { x: 3, y: 4 }
```

`let x` ou `var x` sem inicializador produz `nil`. Shadowing é permitido em blocos aninhados, mas ligações duplicadas em um bloco são rejeitadas. Não há tabela global implícita; todo identificador deve resolver para ligação lexical, upvalue, parâmetro, `self`, ligação de módulo ou nome do prelude.

## Controle de Fluxo

`if` é expressão e comando, com ramos opcionais `else if` e `else`. `while`, `loop` e `for` são laços; `break` e `continue` afetam o laço mais interno. `for` itera intervalos numéricos com passo opcional ou arrays, tabelas e strings.

```elara
let label = if total > 5 { "large" } else { "small" }
for i in 0..10:2 {
    total += i
}
for index, value in [10, 20] {
    print(index, value)
}
```

Separadores de comando são quebras de linha ou `;`. Ponto e vírgula final suprime o valor do bloco. `return` retorna da função ou método mais interno; `return` no topo do módulo é erro de sintaxe.

## Padrões e Match

Padrões incluem `_`, ligações, literais, tuplas, arrays com `..rest` ou `..`, campos de struct, variantes de enum, anotações de tipo, padrões alternativos e guardas. `match` avalia seu sujeito uma vez e seleciona o primeiro braço correspondente; guardas executam após as ligações do padrão e uma guarda falsa continua para o próximo braço.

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

Se nenhum braço corresponder, o runtime levanta `Non-exhaustive match`. Falhas de padrão em `let`/`var` levantam `Pattern match failed`.

## Funções, Closures e Tail Calls

Funções são declaradas com `fn name(params) -> ReturnType { ... }` ou corpo de expressão `fn f(x: int) = x + 1`. Literais de função usam `fn(params) { ... }`. Parâmetros são imutáveis, nomes são únicos e chamadas têm aridade estrita. Parâmetros variádicos usam `...rest` e recebem um array novo; argumentos espalhados usam `...expr`.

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

Closures capturam upvalues compartilhados com escopos externos. Uma chamada direta retornada de função sem `defer` é compilada como tail call e reutiliza o quadro atual. Métodos são funções com `self` implícito e são chamados com `:`.

## Arrays, Tabelas e Metamétodos

Arrays são sequências densas base 0; índices negativos de leitura normalizam para `len + index`; escrever em `len` anexa. Tabelas são mapas hash com chaves string, numéricas, booleanas e outras chaves válidas; `#` retorna tamanho, `in` testa pertencimento e acesso por ponto é açúcar para string.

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

Metatabelas suportam `__index`, `__newindex`, metamétodos aritméticos (`__add`, `__sub`, `__mul`, `__div`, `__mod`, `__pow`), comparação (`__eq`, `__lt`, `__le`), `__len`, `__call`, `__tostring`, `__close` e `__mode` para tabelas fracas (`k`, `v`, `kv`). Tabelas congeladas rejeitam mutação com `Cannot modify frozen table`. Iteração detecta mutação estrutural.

## Defer e Limpeza

`defer { ... }` registra uma closure de zero argumentos e `defer let name = expr` / `defer var name = expr` registra uma ligação de fechamento. Entradas executam em ordem LIFO estrita ao sair de blocos, em `return`, `break`, `continue`, desenrolar de erro e término de fibra. Ligações de fechamento invocam `__close(self, err)`; `nil` e `false` são ignorados. Funções com `defer` não recebem otimização de tail call.

```elara
fn use_resource() {
    defer { print("cleanup") }
    defer let resource = make_resource()
    print("working")
}
```

## Erros e pcall

Erros de runtime carregam status e mensagem; `panic(value)` levanta um payload arbitrário. `pcall(fn, ...args)` é forma especial que retorna `(true, result)` em sucesso ou `(false, error)` em falha capturável. Erros de limite como gás esgotado e falta de memória não são capturados por `pcall`.

```elara
let (ok, value) = pcall(fn() { panic({ code: 7 }) })
assert(not ok)
assert(value.code == 7)
let (assert_ok, message) = pcall(assert, false, "failed")
assert(not assert_ok)
```

## Fibras

`fiber.create(fn)` retorna uma fibra suspensa; a função recebe zero ou um parâmetro. `fiber.resume(fiber, value?)` retorna `(true, yielded_or_returned)` ou `(false, error)`. `yield(expr)` suspende a fibra atual e retorna o valor passado ao próximo `resume`. `fiber.status(fiber)` retorna `"suspended"`, `"running"`, `"normal"` ou `"dead"`.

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

## Módulos e Caminho de Busca

Módulos suportam importação por namespace e importação nomeada. Exports declaram valores, funções, constantes e tipos; tabelas exportadas são congeladas e armazenadas em cache como singletons. Nomes de módulos intrínsecos não podem ser sombreados.

```elara
import "lib/math_ext" as math_ext
import { SCALE, Point, make_point } from "lib/math_ext"

let point = make_point(2, 5)
assert(point:sum() == 7)
```

A resolução de módulos consulta cache, módulos intrínsecos, registro nativo do host, loader do host e caminhos de busca no sistema de arquivos. A ordem de busca da CLI é diretório do script, `.`, diretórios `--lib`, `elara.ini` local, `ELARA_PATH` e ini do sistema. Candidatos são tentados como `.elac`, `.ela`, `init.elac`, `init.ela` e `.so`. Módulos nativos `.so` exportam `elara_open_lib` e são desabilitados em `--sandbox`.

Diagnósticos incluem `Module not found: 'name'`, `Circular module dependency detected: 'name'` e `Relative import requires a file anchor`. `elara.ini` suporta entradas `lib_path` resolvidas contra o diretório do ini.

## Ferramentas de Linha de Comando

Opções de `elara` incluem `-e <code>`, `--gas <N>`, `--mem-limit <N>`, `--sandbox`, `--lib <dir>`, `--disasm`, `--version`/`-v`, `--help`/`-h` e `--` para encerrar opções. Sem script inicia o REPL com prompts `elara> ` e `....> `; valores são impressos via `tostring`, com `:help` e `:quit` disponíveis.

```bash
./target/release/elara --lib demos demos/01_syntax_and_interpolation.ela
./target/release/elara -e 'print("hello")'
./target/release/elara --sandbox --gas 100000 --mem-limit 8388608 script.ela
./target/release/elarac -o build.elac script.ela
./target/release/elarac --strip --check --disasm script.ela
```

Opções de `elarac` são `-o <out.elac>`, `--strip`, `--check`, `--disasm` e `--lib <dir>`; compila um módulo e escreve bytecode `.elac` a menos que `--check` seja usado. Cabeçalhos de bytecode usam versão `0x01.0x00` e são verificados antes da execução.

## Prelude e Biblioteca Padrão

Nomes do prelude estão disponíveis em todo módulo sem import: `print`, `type`, `tostring`, `tonumber`, `int`, `float`, `bool`, `assert`, `panic` e `pcall`. Módulos intrínsecos:

| Módulo | Finalidade |
| --- | --- |
| math | constantes numéricas, arredondamento, funções transcendentais, min/max, random |
| string | indexação por bytes, slice, busca, substituição, helpers UTF-8 |
| array | helpers base 0 push/pop/insert/remove/slice/join/sort/copy |
| table | helpers keys/values/clone/delete/clear/metatables/freeze |
| bit | shifts 64 bits, rotações, operações bitwise, contagens, troca de bytes |
| sys | argumentos, variáveis de ambiente, telemetria de relógio/memória/gás/versão |
| fiber | create/resume/yield/status cooperativo |
| gc | controles collect/step/bytes_used/pause budget |

`sys.version` retorna `Elara 1.0.0`. Valores e operações da biblioteca padrão seguem erros de tipo estritos com mensagens exatas; aritmética de inteiros envolve 64 bits e operações numéricas mistas promovem para float.

## Configuração

`elara.ini` é um arquivo opcional de configuração de busca de módulos. Chaves suportadas são `lib_path` (lista de diretórios ou caminhos separados pelo separador de caminho da plataforma); caminhos resolvem relativos ao diretório do ini. `ELARA_PATH` adiciona diretórios de busca à CLI e `ELARA_SYS_INI` nomeia um arquivo ini de sistema adicional. O runtime não tem manifesto de pacote, lockfile, solver ou registro remoto.
