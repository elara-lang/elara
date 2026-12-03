# Arquitetura do Elara

Elara é uma pequena linguagem de script embutível com VM de bytecode baseada em registradores, coletor de lixo incremental, compilador AOT para bytecode e API de host C99/C++. O projeto prioriza layout de memória previsível e execução determinística em vez de reflexão dinâmica.

## Objetivos de Design

Elara atende hosts que precisam de embutibilidade compacta com tipos explícitos, ligações lexicais estritas, tuplas de primeira classe e um contêiner de bytecode compacto.

| Área | Design Elara |
| --- | --- |
| Arrays | objetos `array` densos, base 0 |
| Ligações | `let` imutável, `var` mutável, `const` dobrado |
| Tipos | anotações opcionais e checagens graduais |
| Structs e enums | descritores nominais com métodos |
| Múltiplos valores | tuplas imutáveis |
| Erros | tuplas de `pcall`, payloads de `panic` |
| Bytecode | contêiner `.elac` com verificador |
| Fronteira de host | API C99/C++ `elara.h` |

## Valores de Runtime

Todo valor de runtime é uma palavra de 64 bits etiquetada. Inteiros pequenos usam uma faixa inline; inteiros maiores alocam células `ObjBoxedI64`. Valores boxeados mantêm a aritmética uniforme sem alargar todos os slots.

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

Cabeçalhos de objetos no heap carregam tipo, bits de cor do GC e ponteiro intrusivo para o próximo objeto. Os objetos incluem `ObjString`, `ObjArray`, `ObjTable`, `ObjTuple`, `ObjStruct`, `ObjEnum`, `ObjClosure`, `ObjProto`, `ObjFiber`, `ObjUserdata` e inteiros boxeados.

### Strings

Strings usam duas camadas. Strings curtas e internadas vivem em um pool de interning e comparam por ponteiro. Strings longas armazenam bytes próprios com hash preguiçoso. Ambas expõem a mesma API orientada a bytes.

### Arrays e Tabelas

`ObjArray` armazena slots `Value` contíguos com tamanho e capacidade. Leituras negativas normalizam para `len - index`; escritas em `len` anexam. `ObjTable` é um hash map Robin Hood de endereçamento aberto cujo cabeçalho fixo tem 64 bytes. Tabelas são apenas mapas; arrays são um tipo separado.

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

Cada entrada guarda chave, valor, hash em cache, distância de sondagem e flags. A iteração registra `version` e acusa erro quando há mutação estrutural.

### Structs, Enums e Tuplas

Descritores de struct e enum guardam nomes de campos, descritores de tipo e tabela opcional de métodos. Instâncias mantêm o payload inline após o cabeçalho fixo. Tuplas são payloads inline imutáveis com aridade; são o único contêiner multivalor e suportam desestruturação e spread.

## Compilador e Bytecode

O compilador emite bytecode de registradores com 68 opcodes. Escopos lexicais resolvem para registradores locais ou upvalues. Constantes ficam em um pool por protótipo e funções aninhadas viram protótipos filhos referenciados por `OP_CLOSURE`.

```text
module proto
  code:        instructions
  constants:   literals and names
  protos:      child function prototypes
  upvalues:    capture descriptors
  line_runs:   compressed line table
```

Opcodes de comparação fundidos consomem um `OP_JMP` final. Caches inline aceleram leitura e escrita de tabelas, acesso a campos e busca de métodos sem mudar a semântica.

### Chamadas, Tuplas e Chamadas Protegidas

Chamadas passam argumentos em registradores consecutivos; formas de array aceitam argumentos espalhados. Resultados são valores únicos, com tuplas carregando múltiplos resultados. `OP_PCALL` invoca um chamável em modo protegido e retorna tuplas `(bool, value)`, ignorando erros de limite não capturáveis.

Tail calls reutilizam o `CallFrame` atual para chamadas diretas em funções sem `defer`. Upvalues ficam abertos enquanto o quadro está ativo e são fechados em células no heap ao sair de escopos ou quadros. Entradas `defer` executam em ordem LIFO ao sair de blocos, retornar, saltar laços, desenrolar erros e encerrar fibras.

### Fibras

Fibras são corrotinas cooperativas com pilha e quadros próprios. `yield` suspende a fibra e entrega um valor; `resume` devolve um valor à expressão suspensa. O status progride entre suspensa, executando, normal e morta.

## Coletor de Lixo

O coletor é mark-and-sweep tricolor incremental. As raízes incluem quadros da VM, upvalues abertos, valores do cache de módulos, fibras, erros, raízes do host e temporários do compilador.

```text
Pause -> Propagate -> Atomic -> Sweep -> Pause
   ^                                  |
   +----------------------------------+
```

Barreiras forward e backward impedem que objetos pretos apontem para objetos brancos recém-alocados ou desvinculados. Tabelas fracas com `__mode` `"k"`, `"v"` ou `"kv"` são processadas na fronteira atômica; entradas brancas são removidas antes da varredura. Finalizadores de userdata executam uma vez antes da varredura liberar o objeto. Falhas de alocação acionam coleta emergencial e depois reportam falta de memória.

## Módulos e Extensões Nativas

A resolução de módulos consulta cache, módulos intrínsecos, registro nativo do host, loader do host e caminho de busca no sistema de arquivos. Nomes intrínsecos são fixos e não podem ser sombreados.

```text
cache -> intrinsic -> native registry -> host loader -> search path
```

A ordem de busca da CLI é diretório do script, diretório atual, diretórios `--lib`, `elara.ini` local, `ELARA_PATH` e ini do sistema. Candidatos são verificados na ordem `.elac`, `.ela`, `init.elac`, `init.ela` e `.so`. Tabelas exportadas são congeladas e armazenadas em cache como singletons.

### Contêiner de Bytecode

Arquivos `.elac` começam com cabeçalho de 32 bytes contendo magic, versão do formato, endianness, tamanho de ponteiro, flags, tamanho do payload e CRC32C. O payload contém tabela de tipos, interface do módulo, árvore de protótipos e metadados de linhas. O carregamento verifica estrutura, índices, constantes, fluxo de controle e tabelas de tipos antes da execução.

Bibliotecas nativas são objetos compartilhados que exportam `elara_open_lib`. O host carrega com busca de símbolo, mantém handles até encerrar o estado e aplica bits de capacidade antes de carregar arquivos ou código nativo.

## Estrutura do Repositório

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

O `Makefile` raiz delega para `elara/Makefile`; scripts em `.make/` implementam builds de debug e release, checagens de qualidade, instalação, desinstalação e empacotamento com `.make/deb.sh`.
