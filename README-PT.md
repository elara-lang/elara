# Elara

Linguagem de script embutível e máquina virtual baseada em registradores.

## Destaques

- Arrays e strings de bytes estritamente base 0 com leitura por índice negativo
- Ligações `let` imutáveis, `var` mutáveis e `const` dobradas em compilação
- Anotações de tipo opcionais com checagens graduais em runtime
- Structs e enums nominais com métodos e correspondência de padrões
- Limpeza determinística LIFO com `defer` e tuplas de erro com `pcall`
- Fibras cooperativas com expressões retomáveis
- Coletor de lixo incremental com tabelas fracas e finalizadores
- Compilador e verificador de bytecode `.elac` antecipado
- API de host C99/C++ com módulos nativos e bits de capacidade sandbox

## Visão Geral

Elara oferece aos hosts uma VM de registradores compacta e uma pequena linguagem de script com coleções explícitas, tipagem gradual e runtime determinístico. Programas compilam para bytecode `.elac` verificado ou executam direto do código-fonte, enquanto hosts C99 e C++ embutem o mesmo engine via `elara/include/elara.h`. O repositório core contém linguagem, compilador, VM, biblioteca padrão intrínseca, CLI, ABI e demos; serviços específicos de domínio pertencem a projetos externos de host ou bibliotecas.

## Pré-requisitos

- Cargo 1.85+ com ferramentas de compilação, lint e formatação
- Um compilador C99 como `cc` para os builds de FFI C e demonstrações nativas
- Nenhum crate externo ou dependência de biblioteca de host é necessário

## Instalação

Compile a toolchain de release a partir do código-fonte:

```bash
git clone <repository-url> elara
cd elara
make build-linux
```

Instale os binários em um prefixo local do usuário (padrão `~/.local/bin`, sobrescreva com `PREFIX`) ou em `/usr/local/bin` para uso em todo o sistema. Pacotes Debian são gerados em `dist/` para instalação manual com `dpkg`:

```bash
make install
make uninstall
make install-system
make uninstall-system
make deb
sudo dpkg -i dist/elara_*.deb
sudo dpkg -r elara
```

## Início Rápido

Compile os binários de depuração e verifique a versão:

```bash
make build
./target/debug/elara --version
```

A saída da versão é `Elara 1.0.0`.

## Uso

### Executar um Script

```bash
./target/debug/elara script.ela
./target/release/elara script.ela
```

### Iniciar o REPL

```bash
./target/debug/elara
```

### Avaliar Código Inline

```bash
./target/debug/elara -e 'print("hello")'
```

### Compilar para Bytecode

```bash
./target/debug/elarac -o script.elac script.ela
./target/release/elara script.elac
```

### Executar com Limites e Sandbox

```bash
./target/release/elara --sandbox --gas 100000 --mem-limit 8388608 script.ela
```

### Usar Diretórios de Biblioteca

```bash
./target/release/elara --lib demos demos/08_modules_and_aot.ela
```

### Executar a Suíte de Demos

```bash
make build-linux
./demos/run_demos.sh
```

## Configuração

A CLI lê arquivos `elara.ini` opcionais na área de trabalho e no local do sistema. Entradas `lib_path` são resolvidas relativas ao diretório do arquivo ini. Variáveis de ambiente adicionam locais de busca para scripts e módulos:

```ini
lib_path = libs:vendor
```

```bash
export ELARA_PATH=/path/to/libraries
export ELARA_SYS_INI=/path/to/elara.ini
```

Capacidades e limites de recursos podem ser definidos por flags da CLI ou pela API C do host. O runtime não tem manifesto de pacote, lockfile, solver ou registro remoto.

## Estrutura do Projeto

```text
elara/                  source library, elara, elarac, tests, and C header
demos/                  language, C host, and native library demos
docs/                   architecture, language, and C FFI guides
.make/                  build, test, packaging, and install scripts
target/debug/           debug binaries and libraries
target/release/         release binaries and libraries
dist/                   generated Debian packages
.cargo/config.toml      shared Cargo target directory
Makefile                root orchestrator delegating to elara/Makefile
```

## Desenvolvimento

```bash
make build
make build-linux
make test
make quality
make install
make uninstall
make install-system
make uninstall-system
make deb
```

## Licença

Este projeto está licenciado sob a Licença MIT — veja [LICENSE](LICENSE) para detalhes.
