# Changelog

All notable changes to `patchng` are documented here and in [CHANGELOG.md](https://github.com/threatpatrols/patchng/blob/main/CHANGELOG.md).

---

## v0.2.1 — 2026-12-31

### Changed
- Aligned CI and Docs workflows to shared reusable workflows in `threatpatrols/github-workflows-public` (`v1.0.0`: `rust-ci.yml`, `security-rust.yml`, `docs-zensical-build.yml`, `docs-zensical.yml`).
- Standardized maintainer and security contact email to `contact@threatpatrols.com` across `Cargo.toml`, `SECURITY.md`, `release.yml`, and documentation.
- Restored standard Apache-2.0 appendix in `LICENSE` for accurate SPDX license detection on GitHub.
- Updated `README.md`, Zensical docs (`index.md`, `install.md`, `security.md`, `project.md`), example comments, issue template, and `.dockerignore` for consistency across Threat Patrols repositories.

---

## v0.2.0 — 2026-12-31

### Added
- **Upstream-change detection**: Compares on-disk target SHA-256 against `last_patched_sha256` and automatically refreshes the clean `.orig` snapshot when an upstream package upgrade modifies a tracked file out-of-band.
- **`--status` CLI flag**: Displays all targets tracked in `--state-dir` (`patched`, `clean`, `drifted`, `created`, `deleted`, `missing`).
- **`--check` CLI flag**: Non-mutating drift check that exits `2` when changes are pending and `0` when converged.
- **JSON Schema**: Published [patchng-v1.schema.json](schema/patchng-v1.schema.json) for editor autocomplete and validation.
- **Security & CI gates**: Added `SECURITY.md`, `CONTRIBUTING.md`, `CHANGELOG.md`, `deny.toml` (`cargo-deny`), and `actionlint` in CI.

### Changed
- Upgraded Rust dependencies (`brotli` 9, `diffy` 0.5, `lol_html` 3, `nix` 0.32, `sha2` 0.11, `toml_edit` 0.25) and GitHub Actions (`upload-pages-artifact` v5.0.1, `action-gh-release` v3.0.6).
- Pinned the `rust:1.101.0-alpine` Docker build image to its immutable multi-arch `@sha256:` manifest digest.

### Security
- Scoped fallback `/tmp` state directory per effective UID (`/tmp/.patchng-state-<uid>`) with `0700` permissions and ownership/symlink validation.
- Bounded `git_binary` patch allocations and zlib decompression to 128 MiB to guard against OOM/zlib-bomb inputs.

---

## v0.1.1 — 2026-12-31

- Split Docker test execution into a dedicated non-LTO `tester` stage for faster builds.
- Switched the GitHub Actions Release workflow from QEMU emulation to native parallel `ubuntu-latest` (`amd64`) and `ubuntu-24.04-arm` (`arm64`) runners.

---

## v0.1.0 — 2026-12-31

- Initial public release of `patchng` with 8 declarative patch engines (`html`, `json`, `yaml`, `toml`, `text`, `diff`, `binary`, `overlay`), out-of-band `.orig` snapshots, compressed sibling handling (`.gz`/`.br`), `expected_sha256` & `when` guards, `--dry-run`/`--diff`/`--restore`/`--make-bsdiff`, privilege drop (`--user`), and `execve` wrapper mode.
- Multi-arch static musl release pipeline (`.tar.gz`, `.deb`, `.rpm`, `SHA256SUMS`, keyless Sigstore Cosign, CycloneDX SBOM, GitHub Build Provenance & SBOM attestations) and Zensical documentation site.
