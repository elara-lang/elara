# Elara

Embeddable scripting language and register-based virtual machine.

## Highlights

- Strict 0-based arrays and byte strings with negative read indexing
- Immutable `let`, mutable `var`, and compile-time folded `const` bindings
- Optional type annotations with gradual runtime checks
- Nominal structs and enums with methods and pattern matching
- Deterministic LIFO `defer` cleanup and `pcall` error tuples
- Cooperative fibers with resumable expressions
- Incremental garbage collector with weak tables and finalizers
- Ahead-of-time `.elac` bytecode compiler and verifier
- C99/C++ host API with native modules and sandbox capability bits

## Overview

Elara gives hosts a compact register VM and a small scripting language with explicit collections, gradual typing, and a deterministic runtime. Programs compile to verified `.elac` bytecode or run directly from source, while C99 and C++ hosts embed the same engine through `elara/include/elara.h`. The core repository contains the language, compiler, VM, intrinsic standard library, CLI, ABI, and demos; domain-specific services belong in external host or library projects.

## Prerequisites

- Cargo 1.85+ with compiler, linter, and formatter tools
- A C99 compiler such as `cc` for the C FFI and native demo builds
- No external crates or host-library dependencies are required

## Installation

Build the release toolchain from source:

```bash
git clone <repository-url> elara
cd elara
make build-linux
```

Install the binaries to a user-local prefix (default `~/.local/bin`, override with `PREFIX`) or to `/usr/local/bin` for system-wide use. Debian packages are generated under `dist/` for manual installation with `dpkg`:

```bash
make install
make uninstall
make install-system
make uninstall-system
make deb
sudo dpkg -i dist/elara_*.deb
sudo dpkg -r elara
```

## Quick Start

Build the debug binaries and check the version:

```bash
make build
./target/debug/elara --version
```

The version output is `Elara 1.0.0`.

## Usage

### Run a Script

```bash
./target/debug/elara script.ela
./target/release/elara script.ela
```

### Start the REPL

```bash
./target/debug/elara
```

### Evaluate Inline Code

```bash
./target/debug/elara -e 'print("hello")'
```

### Compile to Bytecode

```bash
./target/debug/elarac -o script.elac script.ela
./target/release/elara script.elac
```

### Run with Limits and Sandbox

```bash
./target/release/elara --sandbox --gas 100000 --mem-limit 8388608 script.ela
```

### Use Library Directories

```bash
./target/release/elara --lib demos demos/08_modules_and_aot.ela
```

### Run the Demo Suite

```bash
make build-linux
./demos/run_demos.sh
```

## Configuration

The CLI reads optional `elara.ini` files from the working area and system location. `lib_path` entries are resolved relative to the ini file directory. Environment variables add search locations for scripts and modules:

```ini
lib_path = libs:vendor
```

```bash
export ELARA_PATH=/path/to/libraries
export ELARA_SYS_INI=/path/to/elara.ini
```

Capabilities and resource limits can be set through CLI flags or the host C API. The runtime has no package manifest, lockfile, solver, or remote registry.

## Project Layout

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

## Development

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

## License

This project is licensed under the MIT License — see [LICENSE](LICENSE) for details.
