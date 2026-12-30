---
name: add-patcher
description: >-
  Use when adding a new patcher format, adding operations to an existing patcher,
  or extending the YAML manifest schema in patchng.
---

# Adding a Patcher Format or Operation

Follow this checklist whenever adding a new patcher format or extending an existing one in `patchng`.

## 1. Check Constraints Before Adding Crates

- Any new crate in `Cargo.toml` must be **pure Rust** (no C toolchains or `*-sys` bindings) so static musl builds (`linux/amd64` and `linux/arm64`) continue to work out of the box.
- Check binary size impact with `make build && make info`. If a new format adds substantial size (e.g., archive/compression formats), consider gating it behind a Cargo feature flag.
- After editing `Cargo.toml`, run `make lock` so `Cargo.lock` stays reproducible.

## 2. Extend Manifest Schema (`src/config.rs`)

- Add or update structs/variants under `FormatSpec` using `#[serde(rename_all = "snake_case")]`.
- Give every safety-sensitive option a strict, opt-in default (`envsubst: false`, `fuzz: 0`, `same_length: true`, etc.).
- Keep field names consistent with existing formats (`target`, `glob`, `ops`, `when`, `expected_sha256`, `on_missing`, `on_no_match`, `compressed_siblings`).

## 3. Implement the Engine (`src/patchers/`)

- Add `src/patchers/<format>.rs` and export it in `src/patchers/mod.rs`.
- For text-based formats, return `Result<PatchOutcome>` with accurate `matched_ops` and `unmatched_ops` so `on_no_match` (`skip` | `warn` | `fail`) works uniformly.
- Wire execution into `src/main.rs`, ensuring the format participates cleanly in:
  - Out-of-band snapshots (`StateStore`) — never write `.orig`/`.rej` next to targets.
  - Idempotent re-runs (applying against the clean `.orig` snapshot).
  - `--dry-run` (no disk writes) and `--diff` (unified diff to stderr when applicable).
  - `--restore` / `PATCHNG_DISABLE=1` and rule-removal auto-restore.
  - `compressed_siblings` (`remove` | `recompress` | `ignore`).
  - `expected_sha256` pre-patch guard and `when` guards.

## 4. Write Unit & Integration Tests

- Add unit tests inside `src/patchers/<format>.rs` covering happy path, no-match handling, edge cases, and invalid inputs.
- Add integration tests in `tests/integration/<format>.rs` and register `mod <format>;` in `tests/integration/main.rs`.
- Use `common::run_patchng` and `tempfile::TempDir`. Verify:
  1. Initial patch application.
  2. Idempotent second run.
  3. `--dry-run --diff` leaves target untouched.
  4. `--restore` restores original bytes exactly.
  5. `on_no_match` / `on_missing` / `expected_sha256` behavior.

## 5. Update Docs & Examples

- Document the new format or operations in `README.md`.
- Add or update a general-purpose, non-proprietary example under `examples/`.

## 6. Run Full Verification Gate

```bash
make fmt-check
make clippy
make build
make smoke
make info
```
