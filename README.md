# patchng

[![CI](https://github.com/threatpatrols/patchng/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/threatpatrols/patchng/actions/workflows/ci.yml)
[![Docs](https://github.com/threatpatrols/patchng/actions/workflows/docs.yml/badge.svg?branch=main)](https://threatpatrols.github.io/patchng/)
[![Releases](https://img.shields.io/github/v/release/threatpatrols/patchng)](https://github.com/threatpatrols/patchng/releases)
[![License](https://img.shields.io/badge/license-Apache--2.0-teal.svg)](LICENSE)

**Patch Next Generation** — a tiny, zero-dependency, statically linked Rust binary for declaratively patching files across multiple formats with out-of-band `.orig` snapshots, idempotent re-runs, clean rollback, and an optional `execve` wrapper mode.

Built for Linux hosts, systemd services, CI/CD pipelines, static site builds, VMs, and containers alike.

Full documentation is available at **[threatpatrols.github.io/patchng](https://threatpatrols.github.io/patchng/)**.

## Features

- **Zero runtime dependencies**: Static musl binary (~4 MB) — runs anywhere on Linux without `/bin/sh`, `sed`, `jq`, `python`, or GNU `patch`.
- **Multi-format patch engines**:
  - `html` — streaming, byte-preserving CSS-selector DOM rewriter (`lol_html`)
  - `json` — JSON Pointer / dot-path `set`, `merge`, `delete`, `append`
  - `yaml` — path-based `set`, `merge`, `delete`, `append`
  - `toml` — format- and comment-preserving `set`, `merge`, `delete`, `append` (`toml_edit`)
  - `text` — literal/regex replace, anchor insert, prepend/append, `remove_lines`
  - `diff` — single- and multi-file unified `.diff`/`.patch` engine with `base_dir` + `strip` (`-pN`), opt-in `fuzz`, `ignore_crlf`, `ignore_whitespace`, already-applied detection, and per-hunk diagnostics
  - `binary` — byte/hex find-and-replace (with `same_length` safety guard & `pad_byte`), offset writes, `bsdiff` deltas, and `GIT binary patch` (`literal` & `delta`)
  - `overlay` — binary & text file/directory replacement with `only_if_exists`, `dest_glob`, and `envsubst`
- **Pre-patch checksum guard**: Optional `expected_sha256` on single-file, glob, and `overlay` rules verifies the clean target digest before mutating.
- **Safe out-of-band snapshots & rollback**: Snapshots originals to a dedicated state directory (never writing `.orig` or `.rej` files into public webroots), rebuilds idempotently from `.orig` on every run, auto-restores files removed from the manifest, and supports `--restore` / `PATCHNG_DISABLE=1`.
- **Compressed sibling handling**: Automatically removes or recompresses `.gz` and `.br` siblings (`remove` | `recompress` | `ignore`).
- **Dry-run, drift check & status**: `--dry-run --diff` previews exact changes without touching disk, `--check` exits `2` on drift for CI/systemd, and `--status` inspects all tracked targets.
- **Optional wrapper & privilege drop**: Pass `-- CMD [ARGS...]` to hand off directly via `execve` (with optional `--user <user[:group]|uid[:gid]>` privilege drop) for systemd services or container entrypoints.

## Installation

Pre-built static Linux binaries (`amd64` and `arm64`) are published on **[GitHub Releases](https://github.com/threatpatrols/patchng/releases)** in multiple formats:

- **Raw static binary**: `patchng-vX.Y.Z-linux-{amd64,arm64}`
- **Tarball**: `patchng-vX.Y.Z-linux-{amd64,arm64}.tar.gz`
- **Debian / Ubuntu package**: `patchng_X.Y.Z_{amd64,arm64}.deb`
- **RPM package**: `patchng-X.Y.Z-1.{x86_64,aarch64}.rpm`
- **Checksums & Signature**: `SHA256SUMS` and keyless Sigstore Cosign bundle `SHA256SUMS.sigstore.json`
- **SBOM & Attestations**: CycloneDX SBOM (`sbom.cdx.json`) plus GitHub Build Provenance and SBOM attestations

### Build from Source (Docker)

Requires Docker and `make` (produces a statically linked Linux musl binary with no host Rust toolchain required):

```bash
make help            # list available targets
make build           # run unit + integration tests in Docker and export static ./patchng
make build-multiarch # build linux/amd64 + linux/arm64 binaries into ./dist/ with SHA256SUMS
make smoke           # run end-to-end host smoke test (dry-run, patch, restore, execve)
```

## Quick Start (Minimal)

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

## CLI Flags & Environment Variables

```bash
patchng [OPTIONS] [-- CMD [ARGS...]]
```

| Flag | Env Var | Default | Purpose |
| --- | --- | --- | --- |
| `-c, --config <PATH>` | `PATCHNG_CONFIG` | Auto-discovers `./patchng.yaml`, `/etc/patchng/patchng.yaml`, `/app/patchng/patchng.yaml` | YAML patch manifest file or `conf.d/` directory of `*.yaml`/`*.yml` files |
| `-d, --patch-dir <DIR>` | `PATCHNG_DIR` | Parent directory of config | Base dir for relative `from_file` / `overlay` paths |
| `--state-dir <DIR>` | `PATCHNG_STATE_DIR` | `/var/lib/patchng` (fallback `$HOME/.patchng-state`, `/tmp/.patchng-state-<uid>`) | Snapshot storage directory |
| `--disable` | `PATCHNG_DISABLE` | `false` | Skip patching and restore snapshots |
| `--restore` | — | `false` | Restore all snapshotted files |
| `--dry-run` | — | `false` | Compute patches without writing |
| `--check` | — | `false` | Non-mutating drift check (exits `2` if changes pending, `0` if clean) |
| `--status` | — | `false` | Print status of all targets tracked in `--state-dir` and exit |
| `--diff` | — | `false` | Print unified diffs to stderr |
| `--make-bsdiff <OLD> <NEW> <OUT>` | — | — | Generate a `.bsdiff` binary delta file from `OLD` → `NEW` and exit |
| `-u, --user <USER[:GROUP]>` | `PATCHNG_USER` | — | Drop privileges (clears supplementary groups) to named `user[:group]` or `uid[:gid]` before `execve` |
| `--log-level <LEVEL>` | `PATCHNG_LOG_LEVEL` | `info` | `error`, `warn`, `info`, `debug` |

## Configuration (`patchng.yaml`)

If `--config` is omitted, `patchng` checks `--patch-dir` (or `.`, `/etc/patchng`, `/app/patchng`) for `patchng.yaml` / `patchng.yml`. If no config file is found, it logs and exits (or proceeds to `execve` if `-- CMD` was provided).

Editor autocomplete and validation are available via the published JSON Schema — add this comment to the top of your `patchng.yaml`:

```yaml
# yaml-language-server: $schema=https://threatpatrols.github.io/patchng/schema/patchng-v1.schema.json
```

### Top-Level Structure

```yaml
version: 1

defaults:
  on_missing: warn            # skip | warn | fail
  on_no_match: warn           # skip | warn | fail
  compressed_siblings: remove # remove | recompress | ignore

patches:
  - name: optional-label
    target: /path/to/file     # or `glob: /path/to/*.html` (omitted for `overlay` / multi-file `diff`)
    format: html              # html | json | yaml | toml | text | diff | binary | overlay
    when: ...                 # optional condition guard
    expected_sha256: "..."    # optional SHA-256 hex digest guard on clean base target
    on_missing: warn          # optional per-rule override
    on_no_match: warn         # optional per-rule override
    compressed_siblings: remove
    ops: [...]                # format-specific operations
```

- **Chaining**: Multiple rules may target the same file; they execute in order in memory starting from the clean `.orig` snapshot and write once at the end.
- **Relative paths**: `from_file` and `overlay.src` resolve relative to `--patch-dir` unless an absolute path is given.
- **Environment substitution (`envsubst: true`)**: Opt-in per operation/rule so literal `$` in JS/CSS/regex is never expanded unexpectedly. Supports `${VAR}`, `${VAR:-default}` (if unset or empty), `${VAR-default}` (if unset), and `\$` for a literal `$`.

### Guards (`when`) & Failure Policies

All fields inside `when` must evaluate to true for a rule to run:

| Key | Condition |
| --- | --- |
| `env_set: VAR` | Environment variable `VAR` is set and non-empty |
| `env_not_set: VAR` | Environment variable `VAR` is unset or empty |
| `env_equals: { name: VAR, value: "..." }` | `VAR` equals `value` exactly |
| `file_exists: /path/to/file` | Path exists on disk |

Policies (`on_missing` when a target/glob matches no files, `on_no_match` when an op/selector/anchor/diff does not match):

- `skip` — silently ignore (logged at `debug`).
- `warn` — log a warning and continue (default).
- `fail` — abort with non-zero exit (and skip `execve` if running in wrapper mode).

Compressed sibling handling (`compressed_siblings`):

- `remove` — delete `<target>.gz` and `<target>.br` when `<target>` changes or is restored (default).
- `recompress` — regenerate existing `<target>.gz` / `<target>.br` files in-process from the patched bytes.
- `ignore` — leave `.gz`/`.br` siblings untouched.

### Format Reference

#### `html` (Streaming CSS-selector DOM rewriter via `lol_html`)

Each entry in `ops` takes `selector`, `action`, and optional `fallback_selector`, `fallback_action` (defaults to `append`), and `envsubst`:

| `action` | Required fields | Behavior |
| --- | --- | --- |
| `append` / `prepend` | `content` or `from_file` | Insert raw HTML inside the element (before closing / after opening tag) |
| `before` / `after` | `content` or `from_file` | Insert raw HTML as a sibling before/after the element |
| `replace` | `content` or `from_file` | Replace the entire matched element with raw HTML |
| `remove` | — | Delete the matched element |
| `set_inner_html` | `content` or `from_file` | Replace the element's inner HTML |
| `set_text` | `content` or `from_file` | Replace inner content with HTML-escaped plain text |
| `set_attr` | `attr`, `value` | Set or overwrite an attribute on the element |
| `remove_attr` | `attr` | Remove an attribute from the element |

#### `json`, `yaml`, `toml` (Structured data)

`json` also accepts `pretty: true|false` (default `true`). `toml` preserves comments and formatting via `toml_edit`. Paths accept either dot-notation (`app.theme.color`) or JSON Pointer (`/app/theme/color`).

| `action` | Fields | Behavior |
| --- | --- | --- |
| `set` | `path`, `value`, `create` (default `true`), `envsubst` | Set value at `path` (creates missing intermediate objects/tables when `create: true`; `toml` rejects `null` values — use `merge` with `null` to delete keys) |
| `merge` | `path` (optional, defaults to root), `value`, `envsubst` | Deep merge (RFC 7396; `null` deletes keys) |
| `delete` | `path` | Remove key (`json`/`yaml` also support array index deletion; `toml` traverses tables only) |
| `append` | `path`, `value`, `envsubst` | Append `value` to the array at `path` |

#### `text` (Line & string transforms)

| `action` | Fields | Behavior |
| --- | --- | --- |
| `replace` | `find`, `replace` or `from_file`, `all` (default `false`), `envsubst` | Literal string replacement (first match unless `all: true`) |
| `regex_replace` | `pattern`, `replace` or `from_file`, `all` (default `true`), `envsubst` | RE2 regex replacement (supports `$1` / `${name}` captures) |
| `insert_before` / `insert_after` | `anchor`, `content` or `from_file`, `envsubst` | Insert snippet immediately before/after first `anchor` match |
| `prepend` / `append` | `content` or `from_file`, `envsubst` | Insert snippet at start/end of file |
| `remove_lines` | `pattern`, `regex` (default `false`) | Drop lines matching literal substring or regex |

#### `diff` (Unified `.diff` / `.patch` files)

Applies single-file or multi-file unified diffs (`diff -u`, `git diff`, PR `.patch`/`.diff`) with GNU `patch`-inspired capabilities and atomic per-file behavior (if any hunk fails, the target is left untouched and exact `hunk #N (@@ ... @@)` diagnostics are logged):

| Field | Default | Behavior |
| --- | --- | --- |
| `content` / `from_file` | required | Inline unified diff or path to `.diff`/`.patch` file relative to `--patch-dir` |
| `base_dir` | — | Enables **multi-file mode** (like `patch -d <dir>`): parses all `---`/`+++` sections, including file creation (`--- /dev/null`) and deletion (`+++ /dev/null`), with path-traversal protection. Mutually exclusive with `target`/`glob`. |
| `strip` | `1` (in multi-file mode) | Number of leading path components to strip from `---`/`+++` headers (like `patch -pN`) |
| `fuzz` | `0` (strict) | Optional number of leading/trailing context lines per hunk that may be ignored (`0` = exact context; opt-in `1` or `2` for tolerance) |
| `ignore_crlf` | `false` | Normalize LF/CRLF when matching while preserving the target file's line-ending style |
| `ignore_whitespace` | `false` | Ignore whitespace differences when matching context lines |
| `detect_already_applied` | `true` | If a hunk fails forward, check if it matches in reverse (i.e. upstream merged your fix) and skip cleanly with an `INFO` log instead of failing |
| `envsubst` | `false` | Expand `${VAR}` in diff content and `base_dir` |

#### `binary` (Byte/hex patching & binary deltas)

Operates on raw bytes (compiled binaries, `.wasm`, images, firmware) with full `.orig` snapshot/rollback and `expected_sha256` safety guards:

| `action` | Fields | Behavior |
| --- | --- | --- |
| `replace_hex` | `find`, `replace`, `same_length` (default `true`), `all` (default `false`), `offset` (optional) | Find and replace raw hex bytes (spaces/`:`/`_` allowed for readability); rejects length changes unless `same_length: false` |
| `replace_bytes` | `find`, `replace`, `same_length` (default `true`), `pad_byte` (optional `0..255`), `all` (default `false`), `offset` (optional) | Replace UTF-8 byte sequence; setting `pad_byte: 0` pads shorter replacements with NUL bytes to keep ELF/WASM offsets intact |
| `write_at` | `offset`, `hex` or `bytes` | Overwrite exact bytes at `offset` (bounds-checked) |
| `bsdiff` | `from_file` | Apply a `.bsdiff` binary delta (generate one with `patchng --make-bsdiff old.bin new.bin fix.bsdiff`) |
| `git_binary` | `content` or `from_file` | Apply a standard `GIT binary patch` (`literal` or `delta` block produced by `git diff --binary`) |

#### `overlay` (Binary & text file or directory tree copy)

Replaces or installs files (including binary assets such as `.ico`, `.png`, `.jpg`, `.gif`, `.svg`, `.webp`, or fonts). Overwritten files are snapshotted, `.gz`/`.br` siblings are handled per `compressed_siblings`, and newly created files are removed on `--restore` / `PATCHNG_DISABLE=1`.

| Field | Required | Behavior |
| --- | --- | --- |
| `src` | yes | Source file or directory path (relative to `--patch-dir` unless absolute) |
| `dest` | one of `dest` / `dest_glob` | Destination file or directory path |
| `dest_glob` | one of `dest` / `dest_glob` | Glob pattern matching existing files to overwrite with a single file `src` (ideal for hashed bundler assets like `favicon-*.png` or `logo-*.svg`) |
| `only_if_exists` | no (default `false`) | When `true`, never creates missing destination files; missing paths trigger `on_missing` (`skip` / `warn` / `fail`) so upstream asset path moves are caught instead of silently writing to dead paths |
| `envsubst` | no (default `false`) | Expands `${VAR}` in `src`/`dest`/`dest_glob` paths (e.g. `brands/${TENANT}/favicon.ico`) and in valid UTF-8 file contents (binary files are copied verbatim) |

## Why the State Directory (`--state-dir`) Matters

Before modifying any target file for the first time, `patchng` saves an untouched `.orig` snapshot (plus file mode and SHA-256 metadata) into `--state-dir`. On every subsequent run, `patchng` rebuilds each target **from that clean snapshot** rather than re-patching the already-modified file. If an upstream package upgrade modifies a tracked file on disk out-of-band (matching neither the last patched digest nor the original snapshot), `patchng` automatically refreshes the `.orig` baseline and re-applies your manifest cleanly on top of the new file.

This gives you three guarantees:

1. **Idempotent re-runs** — re-running `patchng` (across service restarts, Ansible runs, or reboots) never double-injects tags or fails diffs against already-patched files.
2. **Clean rollback & rule removal** — removing a rule from `patchng.yaml`, running `--restore`, or setting `PATCHNG_DISABLE=1` restores the exact original file (and removes files newly created by `overlay` or `diff`, and recreates files deleted by `diff`).
3. **No `.orig` or `.rej` files leaked in webroots** — storing snapshots outside the target directory prevents web servers from publicly serving backup files.

### Placement Guidelines

- **Multi-app hosts / systemd**: Give each independent manifest its own state directory (e.g. `--state-dir /var/lib/patchng/<app>`) so rule-removal auto-restore stays scoped to that app.
- **Avoid `tmpfs` (such as a `tmpfs`-mounted `/tmp`)**: if `/tmp` is wiped across a reboot or restart while target files persist, losing snapshots causes `patchng` to treat already-patched files as the new originals.
- **Containers**: Keep `--state-dir` on the container's writable rootfs (not a persistent host bind mount) so recreating a container from a newer upstream image starts with a fresh state directory and snapshots the new upstream files cleanly.

## Examples

See [`examples/`](examples/) for complete manifests across standalone hosts, systemd services, CI/CD, and containers:

- [`examples/01-minimal-html/`](examples/01-minimal-html/) — Bare-minimum HTML title/head patch.
- [`examples/02-html-dom-rewriting/`](examples/02-html-dom-rewriting/) — All CSS-selector HTML actions (`append`, `prepend`, `before`, `after`, `replace`, `remove`, `set_inner_html`, `set_text`, `set_attr`, `remove_attr`), fallbacks, `glob`, `envsubst`, and `.gz`/`.br` recompression.
- [`examples/03-structured-configs/`](examples/03-structured-configs/) — `json`, `yaml`, and comment-preserving `toml` patching (`set`, `merge`, `delete`, `append`, JSON Pointer vs. dot-path).
- [`examples/04-text-and-diff/`](examples/04-text-and-diff/) — `text` (`replace`, `regex_replace`, `insert_before`, `insert_after`, `prepend`, `append`, `remove_lines`) and single-file `diff`.
- [`examples/05-overlay-guards-and-systemd/`](examples/05-overlay-guards-and-systemd/) — `overlay`, `when` guards, failure policies, and a `systemd` unit (`sample.service`) with `--user` privilege drop.
- [`examples/06-binary-assets-and-favicons/`](examples/06-binary-assets-and-favicons/) — Replacing binary images (fixed `favicon.ico` with `only_if_exists`, fingerprinted/hashed `favicon-*.png` & `logo-*.svg` via `dest_glob`, icon-set directory overlay, and multi-tenant `src` `envsubst`).
- [`examples/07-multi-file-git-diff/`](examples/07-multi-file-git-diff/) — Applying a multi-file `git diff` `.diff` file (`base_dir`, `strip: 1`, modify + create + delete, `fuzz`, `ignore_crlf`, `ignore_whitespace`, and `detect_already_applied`).
- [`examples/08-container-entrypoint/`](examples/08-container-entrypoint/) — Using `patchng` as a Docker/container PID 1 entrypoint wrapper (`compose.yaml`).
- [`examples/09-binary-patching/`](examples/09-binary-patching/) — Pre-patch `expected_sha256` guard, `replace_hex`, `replace_bytes` (with `pad_byte: 0`), `write_at`, `bsdiff` deltas, and `git_binary` patches.

## Security & Changelog

- See [SECURITY.md](SECURITY.md) (and the [Security & Verification guide](https://threatpatrols.github.io/patchng/security/)) for vulnerability reporting and Cosign/SBOM/attestation verification.
- See [CHANGELOG.md](CHANGELOG.md) for release history and [CONTRIBUTING.md](CONTRIBUTING.md) for contribution guidelines.

## License

Licensed under the [Apache License, Version 2.0](LICENSE) — Copyright 2026 Threat Patrols Pty Ltd.
