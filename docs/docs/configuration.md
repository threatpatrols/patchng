# Configuration & Format Reference

If `--config` is omitted, `patchng` checks `--patch-dir` (or `.`, `/etc/patchng`, `/app/patchng`) for `patchng.yaml` / `patchng.yml`. If no config file is found, it logs and exits cleanly (or proceeds to `execve` if `-- CMD` was provided).

!!! tip "Editor autocomplete & validation (JSON Schema)"
    Add this header to the top of your `patchng.yaml` to enable schema validation and autocomplete in VS Code, JetBrains IDEs, and `yaml-language-server`:

    ```yaml
    # yaml-language-server: $schema=https://threatpatrols.github.io/patchng/schema/patchng-v1.schema.json
    ```

---

## Top-Level Manifest Structure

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
    expected_sha256: "..."    # optional SHA-256 hex digest guard on clean base target (single-file/glob & overlay)
    on_missing: warn          # optional per-rule override
    on_no_match: warn         # optional per-rule override
    compressed_siblings: remove
    ops: [...]                # format-specific operations
```

- **Chaining**: Multiple rules may target the same file; they execute in order in memory starting from the clean `.orig` snapshot and write once at the end.
- **Relative paths**: `from_file` and `overlay.src` resolve relative to `--patch-dir` unless an absolute path is given.
- **Environment substitution (`envsubst: true`)**: Opt-in per operation/rule so literal `$` in JavaScript, CSS, or regular expressions is never expanded unexpectedly. Supports `${VAR}`, `${VAR:-default}` (if unset or empty), `${VAR-default}` (if unset), and `\$` for a literal `$`.

---

## Guards (`when`) & Failure Policies

All fields inside `when` must evaluate to true for a rule to run:

| Key | Condition |
| --- | --- |
| `env_set: VAR` | Environment variable `VAR` is set and non-empty |
| `env_not_set: VAR` | Environment variable `VAR` is unset or empty |
| `env_equals: { name: VAR, value: "..." }` | `VAR` equals `value` exactly |
| `file_exists: /path/to/file` | Path exists on disk |

### Failure Policies (`on_missing`, `on_no_match`)

- `skip` — silently ignore (logged at `debug`).
- `warn` — log a warning and continue (default).
- `fail` — abort with non-zero exit (and skip `execve` if running in wrapper mode).

### Compressed Sibling Policies (`compressed_siblings`)

- `remove` — delete `<target>.gz` and `<target>.br` when `<target>` changes or is restored (default).
- `recompress` — regenerate existing `<target>.gz` / `<target>.br` files in-process from the patched bytes.
- `ignore` — leave `.gz`/`.br` siblings untouched.

---

## Format Reference

### `html` — Streaming CSS-Selector DOM Rewriter

Powered by `lol_html` (byte-preserving, streaming HTML rewriter). Each entry in `ops` takes `selector`, `action`, and optional `fallback_selector`, `fallback_action` (defaults to `append`), and `envsubst`:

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

---

### `json`, `yaml`, `toml` — Structured Data

`json` also accepts `pretty: true|false` (default `true`). `toml` preserves comments and formatting via `toml_edit`. Paths accept either dot-notation (`app.theme.color`) or JSON Pointer (`/app/theme/color`).

| `action` | Fields | Behavior |
| --- | --- | --- |
| `set` | `path`, `value`, `create` (default `true`), `envsubst` | Set value at `path` (creates missing intermediate objects/tables when `create: true`; `toml` rejects `null` values — use `merge` with `null` to delete keys) |
| `merge` | `path` (optional, defaults to root), `value`, `envsubst` | Deep merge (RFC 7396; `null` deletes keys) |
| `delete` | `path` | Remove key (`json`/`yaml` also support array index deletion; `toml` traverses tables only) |
| `append` | `path`, `value`, `envsubst` | Append `value` to the array at `path` |

---

### `text` — Line & String Transforms

| `action` | Fields | Behavior |
| --- | --- | --- |
| `replace` | `find`, `replace` or `from_file`, `all` (default `false`), `envsubst` | Literal string replacement (first match unless `all: true`) |
| `regex_replace` | `pattern`, `replace` or `from_file`, `all` (default `true`), `envsubst` | RE2 regex replacement (supports `$1` / `${name}` captures) |
| `insert_before` / `insert_after` | `anchor`, `content` or `from_file`, `envsubst` | Insert snippet immediately before/after first `anchor` match |
| `prepend` / `append` | `content` or `from_file`, `envsubst` | Insert snippet at start/end of file |
| `remove_lines` | `pattern`, `regex` (default `false`) | Drop lines matching literal substring or regex |

---

### `diff` — Unified `.diff` / `.patch` Engine

Applies single-file or multi-file unified diffs (`diff -u`, `git diff`, PR `.patch`/`.diff`) atomically per file. If any hunk fails, the target is left untouched and exact `hunk #N (@@ ... @@)` diagnostics are logged.

| Field | Default | Behavior |
| --- | --- | --- |
| `content` / `from_file` | required | Inline unified diff or path to `.diff`/`.patch` file relative to `--patch-dir` |
| `base_dir` | — | Enables **multi-file mode** (like `patch -d <dir>`): parses all `---`/`+++` sections, including file creation (`--- /dev/null`) and deletion (`+++ /dev/null`), with path-traversal protection. Mutually exclusive with `target`/`glob`. |
| `strip` | `1` (in multi-file mode) | Number of leading path components to strip from `---`/`+++` headers (like `patch -pN`) |
| `fuzz` | `0` (strict) | Optional number of leading/trailing context lines per hunk that may be ignored (`0` = exact context; opt-in `1` or `2` for tolerance) |
| `ignore_crlf` | `false` | Normalize LF/CRLF when matching while preserving the target file's line-ending style |
| `ignore_whitespace` | `false` | Ignore whitespace differences when matching context lines |
| `detect_already_applied` | `true` | If a hunk fails forward, check if it matches in reverse (e.g. upstream merged your fix) and skip cleanly with an `INFO` log instead of failing |
| `envsubst` | `false` | Expand `${VAR}` in diff content and `base_dir` |

---

### `binary` — Byte/Hex Patching & Binary Deltas

Operates on raw bytes (compiled binaries, `.wasm`, images, firmware) with full `.orig` snapshot/rollback and `expected_sha256` safety guards:

| `action` | Fields | Behavior |
| --- | --- | --- |
| `replace_hex` | `find`, `replace`, `same_length` (default `true`), `all` (default `false`), `offset` (optional) | Find and replace raw hex bytes (spaces/`:`/`_` allowed for readability); rejects length changes unless `same_length: false` |
| `replace_bytes` | `find`, `replace`, `same_length` (default `true`), `pad_byte` (optional `0..255`), `all` (default `false`), `offset` (optional) | Replace UTF-8 byte sequence; setting `pad_byte: 0` pads shorter replacements with NUL bytes to keep ELF/WASM offsets intact |
| `write_at` | `offset`, `hex` or `bytes` | Overwrite exact bytes at `offset` (bounds-checked) |
| `bsdiff` | `from_file` | Apply a `.bsdiff` binary delta (generate one with `patchng --make-bsdiff old.bin new.bin fix.bsdiff`) |
| `git_binary` | `content` or `from_file` | Apply a standard `GIT binary patch` (`literal` or `delta` block produced by `git diff --binary`) |

---

### `overlay` — Binary & Text File/Directory Copy

Replaces or installs files (including binary assets such as `.ico`, `.png`, `.jpg`, `.gif`, `.svg`, `.webp`, or fonts). Overwritten files are snapshotted, `.gz`/`.br` siblings are handled per `compressed_siblings`, and newly created files are removed on `--restore` / `PATCHNG_DISABLE=1`.

| Field | Required | Behavior |
| --- | --- | --- |
| `src` | yes | Source file or directory path (relative to `--patch-dir` unless absolute) |
| `dest` | one of `dest` / `dest_glob` | Destination file or directory path |
| `dest_glob` | one of `dest` / `dest_glob` | Glob pattern matching existing files to overwrite with a single file `src` (ideal for hashed bundler assets like `favicon-*.png` or `logo-*.svg`) |
| `only_if_exists` | no (default `false`) | When `true`, never creates missing destination files; missing paths trigger `on_missing` (`skip` / `warn` / `fail`) |
| `envsubst` | no (default `false`) | Expands `${VAR}` in `src`/`dest`/`dest_glob` paths (e.g. `brands/${TENANT}/favicon.ico`) and in valid UTF-8 file contents (binary files are copied verbatim) |
