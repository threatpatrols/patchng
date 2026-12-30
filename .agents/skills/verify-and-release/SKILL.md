---
name: verify-and-release
description: >-
  Use when verifying changes before a commit, auditing binary size/linkage,
  refreshing Cargo.lock, or cutting a multi-arch release of patchng.
---

# Verification & Release Runbook

Use this procedure to validate changes locally or prepare a tagged release. All build and lint targets run inside the pinned `rust:1.101.0-alpine` Docker image defined in `Makefile` and `Dockerfile`.

## Pre-Commit Verification Gate

Run in order and require zero warnings/failures:

```bash
make fmt-check   # or 'make fmt' first if formatting changes are needed
make clippy      # cargo clippy --all-targets -- -D warnings
make build       # runs full unit + integration test suite in release mode, exports ./patchng
make smoke       # end-to-end host smoke test (dry-run, diff, patch, .gz removal, execve, restore)
make info        # confirm static-pie musl linkage, version, and binary size (~4 MB)
```

Verify from `make info`:
- `file ./patchng` reports a statically linked (`static-pie linked`) stripped ELF binary.
- Binary size has not regressed unexpectedly.
- `./patchng --version` matches `Cargo.toml`.

## Dependency Updates

When changing dependencies in `Cargo.toml`:

1. Run `make lock` to regenerate `Cargo.lock` with the pinned Rust toolchain.
2. Run `make build-no-cache` to verify a clean dependency build from scratch.
3. Audit `make info` for binary size impact and confirm no dynamic linkage was introduced.

## Cutting a Release

1. Bump `version` in `Cargo.toml` and run `make lock`.
2. Update `README.md` if features, flags, or binary size notes changed.
3. Run the full Pre-Commit Verification Gate above.
4. Build multi-arch release artifacts (`linux/amd64` + `linux/arm64`) and checksums:
   ```bash
   make build-multiarch
   ```
   Verify `dist/SHA256SUMS` lists both platform binaries.
5. Commit changes and create an annotated tag `vX.Y.Z` (only push if explicitly requested by the user).
