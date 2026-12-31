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
make build       # runs full unit + integration test suite, exports ./patchng
make smoke       # end-to-end host smoke test (dry-run, diff, patch, .gz removal, execve, restore)
make info        # confirm static-pie musl linkage, version, and binary size (~4 MB)
```

Verify from `make info`:
- `file ./patchng` reports a statically linked (`static-pie linked`) stripped ELF binary.
- Binary size has not regressed unexpectedly.
- `./patchng --version` matches `Cargo.toml`.

## Dependency Updates

All ecosystems are dependencies and must follow the **14-day cooldown** and **immutable reference (hash/digest)** policy (matching `.github/dependabot.yml` and `docs/pyproject.toml`):

- **Rust crates** (`Cargo.toml` / `Cargo.lock`): Apply updates ≥14 days old, then run `make lock` (or apply verified Dependabot lockfile updates), `make clippy`, and `make build-no-cache`. Audit `make info` for binary size impact and confirm no dynamic linkage was introduced.
- **GitHub Actions** (`.github/workflows/*.yml`): Treat workflow actions as dependencies; update to releases ≥14 days old and always pin to the full 40-character commit SHA with a `# vX.Y.Z` comment.
- **Docker base images** (`Dockerfile` / `Makefile`): Keep the Rust Alpine base image updated (≥14 days old) and pinned to its multi-arch `@sha256:...` manifest digest.
- **Docs tooling** (`docs/pyproject.toml` / `docs/uv.lock`): Keep `exclude-newer = "14 days ago"` in `docs/pyproject.toml` and verify with `make docs-sync && make docs-build`.

## Cutting a Release

1. Check open Dependabot PRs / remote branches (`git fetch origin`) and apply any eligible updates across Rust, GitHub Actions, Docker, and docs.
2. Bump `version` in `Cargo.toml`, update `Cargo.lock` and `docs/docs/install.md` if applicable.
3. Update `README.md` if features, flags, or binary size notes changed.
4. Run the full Pre-Commit Verification Gate above (plus `make docs-build`).
5. Commit changes and create an annotated tag `vX.Y.Z` (only push if explicitly requested by the user).
