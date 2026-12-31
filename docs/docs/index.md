# patchng

**Patch Next Generation** — a standalone, zero-dependency, statically linked Rust binary for declaratively patching files across multiple formats with out-of-band `.orig` snapshots, idempotent re-runs, clean rollback, and an optional `execve` wrapper mode.

Built for Linux hosts, `systemd` services, CI/CD pipelines, static site builds, VMs, and containers alike.

---

## Quick Start

Create a `patchng.yaml` manifest:

```yaml
version: 1

patches:
  - name: brand-index
    target: /var/www/foobar/index.html
    format: html
    ops:
      - selector: title
        action: set_text
        content: "Foobar Portal"
```

Preview, apply, or roll back from the command line:

```bash
patchng --dry-run --diff   # preview unified diff without modifying files
patchng                    # auto-discovers ./patchng.yaml and applies patches
patchng --restore          # restore all patched files from clean snapshots
```

---

## Features

- **Zero runtime dependencies**: Static musl binary (~4 MB) — runs anywhere on Linux without `/bin/sh`, `sed`, `jq`, `python`, or GNU `patch`.
- **Multi-format patch engines**: `html`, `json`, `yaml`, `toml`, `text`, `diff`, `binary`, and `overlay`.
- **Pre-patch checksum guard**: Optional `expected_sha256` on single-file, glob, and `overlay` rules verifies the clean target digest before mutating.
- **Safe out-of-band snapshots & rollback**: Snapshots originals to a dedicated `--state-dir` (never writing `.orig` or `.rej` files into target directories or public webroots), rebuilds idempotently from `.orig` on every run, auto-restores files removed from the manifest, and supports `--restore` / `PATCHNG_DISABLE=1`.
- **Compressed sibling handling**: Automatically removes or recompresses `.gz` and `.br` siblings (`remove` | `recompress` | `ignore`).
- **Dry-run, drift check & status**: `--dry-run --diff` previews exact changes without touching disk, `--check` exits `2` on drift for CI/systemd, and `--status` inspects all tracked targets.
- **Optional wrapper & privilege drop**: Pass `-- CMD [ARGS...]` to hand off directly via `execve` (with optional `--user <user[:group]|uid[:gid]>` privilege drop) for `systemd` services or container entrypoints.

---

## Capabilities

| Capability | What it does | Benefit |
| --- | --- | --- |
| **HTML DOM Rewriting** | Streaming, byte-preserving CSS-selector rewriter (`lol_html`) with 10 actions and fallback selectors | Patches HTML cleanly without reformatting or breaking surrounding markup |
| **Structured Configs** | Path-based `set`, `merge`, `delete`, `append` across JSON, YAML, and comment-preserving TOML (`toml_edit`) | Declarative config mutations without fragile regex or `jq`/`yq` pipelines |
| **Text & Unified Diffs** | Literal/regex transforms plus single- and multi-file `.diff`/`.patch` with `strip`, opt-in `fuzz`, and reverse-hunk detection | Applies upstream fixes or custom patches atomically with per-hunk diagnostics |
| **Binary Patching** | `replace_hex`, `replace_bytes` (with `same_length` & `pad_byte`), `write_at`, `bsdiff`, and `GIT binary patch` | Safely patches binaries, `.wasm`, images, and firmware with SHA-256 guards |
| **File & Tree Overlays** | Binary/text file and directory replacement with `only_if_exists`, `dest_glob`, and opt-in `envsubst` | Replaces hashed bundler assets (`favicon-*.png`) or templates with full rollback |
| **Out-of-Band Snapshots** | Stores clean `.orig` baselines in `--state-dir` and replays rules from baseline on every run | Guarantees idempotent re-runs, clean `--restore`, and zero leaked `.orig`/`.rej` files |
| **Privilege Drop & `execve`** | Drops supplementary groups, GID, and UID before replacing itself with `CMD` | Works as a zero-overhead `systemd` wrapper or container PID 1 entrypoint |

---

## Guided Tour

- **[Installation & CLI](install.md)**: Pre-built packages, building static musl binaries, CLI flags, environment variables, and `systemd` / container integration.
- **[Configuration & Formats](configuration.md)**: Complete `patchng.yaml` schema, guards, policies, and all 8 patcher format references.
- **[How It Works](workflow.md)**: Snapshot lifecycle, upstream-change detection, atomic writes, compressed siblings, and `--state-dir` guidelines.
- **[Security & Verification](security.md)**: Threat model, keyless Sigstore Cosign, CycloneDX SBOM, and GitHub attestation verification.
- **[Troubleshooting](troubleshooting.md)**: Common operational issues, upstream upgrades, read-only bind mounts, and `--check` exit codes.
- **[Examples](examples.md)**: Walkthrough of the 9 runnable examples in `examples/`.
