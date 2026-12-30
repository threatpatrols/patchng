.DEFAULT_GOAL := help

BINARY       := patchng
RUST_VERSION := 1.101.0
RUST_IMAGE   := rust:$(RUST_VERSION)-alpine
DOCKER_OPTS  ?= --progress plain
PLATFORMS    ?= linux/amd64,linux/arm64
DOCS_UV      := UV_PROJECT_ENVIRONMENT=$(HOME)/.local/venvs/patchng-docs UV_CACHE_DIR=/tmp/.uv-cache-patchng-docs UV_LINK_MODE=copy uv

.PHONY: help build build-no-cache build-multiarch test clippy fmt fmt-check lock smoke info docs-sync docs-build docs-serve clean

help: ## Show available targets
	@printf "Usage: make <target>\n\nTargets:\n"
	@awk 'BEGIN {FS = ":.*## "} /^[a-zA-Z0-9_-]+:.*## / {printf "  %-16s %s\n", $$1, $$2}' $(MAKEFILE_LIST)

build: ## Build static musl binary via Docker and export ./patchng
	docker build $(DOCKER_OPTS) --build-arg RUST_VERSION=$(RUST_VERSION) --output type=local,dest=. .
	chmod +x ./$(BINARY)
	ls -lh ./$(BINARY)
	./$(BINARY) --version

build-no-cache: ## Rebuild static musl binary via Docker without cache
	$(MAKE) build DOCKER_OPTS="$(DOCKER_OPTS) --no-cache"

build-multiarch: ## Build static binaries for $(PLATFORMS) into ./dist/ with SHA256SUMS
	mkdir -p dist
	docker buildx build $(DOCKER_OPTS) \
		--platform $(PLATFORMS) \
		--build-arg RUST_VERSION=$(RUST_VERSION) \
		--output type=local,dest=dist .
	@cd dist && find . -type f -name '$(BINARY)' | sort | xargs sha256sum > SHA256SUMS && cat SHA256SUMS

test: ## Run unit and integration tests inside Docker builder stage
	docker build $(DOCKER_OPTS) --build-arg RUST_VERSION=$(RUST_VERSION) --target builder .

clippy: ## Run cargo clippy lints inside pinned rust-alpine container
	docker run --rm -v "$(CURDIR):/src:ro" -w /src $(RUST_IMAGE) \
		sh -c 'apk add --no-cache musl-dev >/dev/null && rustup component add clippy && cargo clippy --all-targets --target-dir /tmp/target -- -D warnings'

fmt: ## Format Rust source files in-place using rustfmt
	docker run --rm -u "$$(id -u):$$(id -g)" -v "$(CURDIR):/src" -w /src $(RUST_IMAGE) \
		sh -c 'rustup component add rustfmt >/dev/null 2>&1 || true; cargo fmt'

fmt-check: ## Check Rust formatting (cargo fmt --check)
	docker run --rm -v "$(CURDIR):/src" -w /src $(RUST_IMAGE) \
		sh -c 'rustup component add rustfmt && cargo fmt --check'

lock: ## Generate or refresh Cargo.lock for reproducible builds
	docker run --rm -u "$$(id -u):$$(id -g)" -v "$(CURDIR):/src" -w /src $(RUST_IMAGE) \
		cargo generate-lockfile

smoke: ## Run host smoke test against exported ./patchng binary
	@test -x ./$(BINARY) || (echo "Error: ./$(BINARY) not found; run 'make build' first" >&2; exit 1)
	@TMPDIR="$$(mktemp -d)"; \
	trap 'rm -rf "$$TMPDIR"' EXIT; \
	printf '<html><head><title>Upstream</title></head><body></body></html>\n' > "$$TMPDIR/index.html"; \
	printf 'stale' > "$$TMPDIR/index.html.gz"; \
	printf 'version: 1\npatches:\n  - name: smoke\n    target: %s/index.html\n    format: html\n    ops:\n      - selector: title\n        action: set_text\n        content: Branded\n' "$$TMPDIR" > "$$TMPDIR/patchng.yaml"; \
	./$(BINARY) --config "$$TMPDIR/patchng.yaml" --state-dir "$$TMPDIR/state" --dry-run --diff; \
	./$(BINARY) --config "$$TMPDIR/patchng.yaml" --state-dir "$$TMPDIR/state" -- /bin/echo "execve-ok"; \
	grep -q '<title>Branded</title>' "$$TMPDIR/index.html"; \
	test ! -e "$$TMPDIR/index.html.gz"; \
	./$(BINARY) --config "$$TMPDIR/patchng.yaml" --state-dir "$$TMPDIR/state" --restore; \
	grep -q '<title>Upstream</title>' "$$TMPDIR/index.html"; \
	echo "[smoke] PASS"

info: ## Show exported binary size, linkage, and version
	@test -x ./$(BINARY) || (echo "Error: ./$(BINARY) not found; run 'make build' first" >&2; exit 1)
	ls -lh ./$(BINARY)
	file ./$(BINARY)
	./$(BINARY) --version

docs-sync: ## Sync documentation dependencies (isolated uv venv)
	cd docs && $(DOCS_UV) sync

docs-build: ## Build documentation site with Zensical (--clean --strict)
	cd docs && $(DOCS_UV) run zensical build --clean --strict

docs-serve: ## Serve documentation locally with live reload
	cd docs && $(DOCS_UV) run zensical serve

clean: ## Remove exported binary, dist/, target/, and built docs
	rm -rf ./$(BINARY) ./dist ./target ./docs/site ./docs/.cache
