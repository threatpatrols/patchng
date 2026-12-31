---
description: Core architecture, design guardrails, build workflow, and testing conventions for patchng.
---

# patchng Project Rules

`patchng` (Patch Next Generation) is a standalone, zero-dependency, statically linked Rust CLI (Apache-2.0, Copyright 2026 Threat Patrols Pty Ltd) for declaratively patching files across multiple formats with out-of-band `.orig` snapshots, idempotent re-runs, clean rollback, and an optional `execve` wrapper mode.

## Repository Map

- `src/main.rs` — CLI (`clap`), env vars (`PATCHNG_*`), config auto-discovery (`.` -> `/etc/patchng` -> `/app/patchng`), `conf.d` directory loading, `--dry-run`/`--diff`/`--restore`/`--make-bsdiff`, privilege drop, `execve`.
- `src/config.rs` — YAML manifest schema (`version: 1`, `defaults`, `patches`, `FormatSpec`, `WhenGuard`, `FailurePolicy`, `CompressedPolicy`).
- `src/state.rs` — Out-of-band snapshot store (`/var/lib/patchng` -> `$HOME/.patchng-state` -> `/tmp/.patchng-state`), atomic writes, permission/ownership preservation, `.gz`/`.br` sibling policy, rule-removal auto-restore.
- `src/envsubst.rs` — Opt-in `${VAR}`, `${VAR:-default}`, `${VAR-default}`, `\$` expansion.
- `src/patchers/` — Format engines (`html`, `json`, `yaml`, `toml`, `text`, `diff`, `binary`, `overlay`) exported via `mod.rs` (`PatchOutcome`).
- `tests/integration/` — Single-binary integration test suite (`main.rs` entry + `common.rs` helper + domain modules).
- `examples/` — General-purpose Linux usage examples (`01-*` through `09-*`).
- `docs/` — Zensical documentation site (`docs/zensical.toml`, `docs/pyproject.toml`, `docs/docs/*.md`).
- `Dockerfile` & `Makefile` — Pinned `rust:1.101.0-alpine` musl static-pie build, tests, clippy, rustfmt, multi-arch `dist/` + `SHA256SUMS`, host smoke test, and isolated `uv` Zensical docs targets.

## Non-Negotiable Design Guardrails

1. **Out-of-band state only**: Never write `.orig`, `.rej`, backup, or sidecar files next to target files. All snapshots and state live under `--state-dir` (`src/state.rs`).
2. **100% non-interactive**: Never prompt on stdin or require a TTY.
3. **Safe-by-default semantics**:
   - `fuzz: 0` strict matching by default in `diff`.
   - `envsubst: false` opt-in by default everywhere.
   - `same_length: true` default for binary `replace_bytes`/`replace_hex` ops.
   - Enforce path-traversal guards on multi-file diffs and overlay destinations.
   - Always reconstruct idempotently from clean `.orig` snapshots on re-runs.
4. **Pure Rust, static musl, tight binary size**:
   - Do not add C dependencies (`*-sys`, OpenSSL, etc.) or runtime shared-library dependencies; the release binary must remain a stripped static-pie musl executable (`make info`).
   - Keep binary size tight (~4 MB; `Cargo.toml` uses `opt-level = "z"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true`). Consider optional Cargo feature flags for heavy new formats.
5. **General-purpose Linux positioning**: Keep docs, CLI help, and examples general-purpose Linux (hosts, `systemd`, CI/CD, static sites, VMs, containers) — never Docker-only, and never include proprietary or deployment-specific names.

## Dependency & Supply-Chain Policy

Dependencies across **all** ecosystems must be actively maintained, not just Rust crates:

- **Covered ecosystems**:
  - Rust crates (`Cargo.toml`, `Cargo.lock`)
  - GitHub Actions (`.github/workflows/*.yml`)
  - Docker base images (`Dockerfile`, `Makefile`)
  - Python/uv documentation tooling (`docs/pyproject.toml`, `docs/uv.lock`)
- **14-day cooldown period**: Apply available dependency updates once they have passed a **14-day cooldown** since publication to allow SBOM/vulnerability/malware detection (matching `.github/dependabot.yml` `cooldown.default-days: 14` and `docs/pyproject.toml` `exclude-newer = "14 days ago"`). Only bypass the cooldown for urgent security fixes.
- **Immutable references (hashes/digests/lockfiles)**: Always use immutable references wherever supported:
  - **GitHub Actions**: Pin every `uses:` to a full 40-character commit SHA with a version comment (e.g., `uses: actions/checkout@<sha> # v7.0.1`). Never use floating tags (`@v4`, `@main`).
  - **Docker images**: Pin exact version tags and immutable `@sha256:...` multi-arch manifest digests in `Dockerfile` and `Makefile`.
  - **Lockfiles**: Commit and keep `Cargo.lock` and `docs/uv.lock` strictly in sync with their manifests.
- **Check pending updates before release**: Fetch remote branches / check open Dependabot PRs before cutting a release so eligible updates are folded in and verified before tagging.

## Build, Lint, and Test Workflow

Prefer the `Makefile` targets (which run inside the pinned `rust:1.101.0-alpine` Docker image so results match CI and releases regardless of host Rust toolchain):

- `make fmt` / `make fmt-check` — format / check formatting.
- `make clippy` — runs `cargo clippy --all-targets -- -D warnings` (0 warnings required).
- `make test` — runs unit + integration tests in the Docker builder stage.
- `make build` — runs `cargo test --release` and exports static `./patchng`.
- `make smoke` — end-to-end host smoke test against `./patchng`.
- `make info` — checks exported binary size, static linkage, and version.
- `make lock` — refreshes `Cargo.lock` whenever `Cargo.toml` dependencies change.
- `make docs-sync` / `make docs-build` / `make docs-serve` — syncs, builds (`--clean --strict`), and previews the Zensical docs site using an isolated `uv` venv outside the repo.

## Testing & Documentation Conventions

- Place focused unit tests in `#[cfg(test)] mod tests` within each `src/` module.
- Place end-to-end CLI tests in `tests/integration/`, registered in `tests/integration/main.rs`. Always invoke the binary via `common::run_patchng` (which clears `PATCHNG_*` env vars to prevent host environment leakage) and use `tempfile::TempDir` for isolated target and state directories.
- When changing manifest schema, CLI flags, env vars, or patcher operations, update `README.md`, `docs/docs/`, and relevant `examples/` in the same change.
- Keep `.dockerignore` updated if new non-build top-level directories or docs are added so Docker build caching stays fast.
