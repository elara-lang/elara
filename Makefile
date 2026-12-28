MAKEFLAGS += --no-print-directory

.DEFAULT_GOAL := help

.PHONY: build build-linux check clean deb fmt help install install-system lint quality run setup test uninstall uninstall-system

help: ## Show available targets
	@$(MAKE) -C elara help

setup: ## Fetch crate dependencies
	@$(MAKE) -C elara setup

build: ## Debug build into target/debug/
	@$(MAKE) -C elara build

build-linux: ## Release build for Linux into target/release/
	@$(MAKE) -C elara build-linux

run: ## Run debug binary
	@$(MAKE) -C elara run

test: ## Run cargo test
	@$(MAKE) -C elara test

check: ## Type-check with cargo check
	@$(MAKE) -C elara check

lint: ## Run clippy
	@$(MAKE) -C elara lint

fmt: ## Format with rustfmt
	@$(MAKE) -C elara fmt

quality: ## fmt + clippy + test
	@$(MAKE) -C elara quality

install: ## Install to ~/.local/bin (requires prior make build-linux)
	@$(MAKE) -C elara install

uninstall: ## Remove from ~/.local/bin (sudo only if needed)
	@$(MAKE) -C elara uninstall

install-system: ## Install to /usr/local/bin (requires prior make build-linux)
	@$(MAKE) -C elara install-system

uninstall-system: ## Remove from /usr/local/bin
	@$(MAKE) -C elara uninstall-system

deb: ## Build a .deb into dist/ (requires prior make build-linux)
	@$(MAKE) -C elara deb

clean: ## Remove target/ and dist/
	@$(MAKE) -C elara clean
