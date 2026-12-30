# Examples

Below are 9 complete, runnable examples covering every patcher format and deployment mode — from minimal HTML branding to multi-file `git diff` bundles, `systemd` privilege drop, container entrypoints, and binary patching. Each page includes the full manifest, any companion files, and a step-by-step explanation.

| Example | Formats / Features Demonstrated |
| --- | --- |
| **[01 — Minimal HTML](examples/01-minimal-html.md)** | Bare-minimum HTML `<title>` replacement with fallback and `<head>` snippet injection |
| **[02 — HTML DOM Rewriting](examples/02-html-dom-rewriting.md)** | All 10 CSS-selector HTML actions, `fallback_selector`, `glob`, `envsubst`, and `.gz`/`.br` recompression |
| **[03 — Structured Configs](examples/03-structured-configs.md)** | `json`, `yaml`, and comment-preserving `toml` (`set`, `merge`, `delete`, `append`, JSON Pointer vs. dot-path) |
| **[04 — Text & Unified Diff](examples/04-text-and-diff.md)** | `text` transforms (`replace`, `regex_replace`, `insert_before`/`after`, `prepend`/`append`, `remove_lines`) and single-file `diff` |
| **[05 — Overlay, Guards & Systemd](examples/05-overlay-guards-and-systemd.md)** | `overlay`, `when` guards, failure policies, and a `systemd` unit (`sample.service`) with `--user` privilege drop |
| **[06 — Binary Assets & Favicons](examples/06-binary-assets-and-favicons.md)** | Replacing binary images (`favicon.ico` with `only_if_exists`, fingerprinted `favicon-*.png` via `dest_glob`, directory overlay, multi-tenant `envsubst`) |
| **[07 — Multi-File Git Diff](examples/07-multi-file-git-diff.md)** | Multi-file `git diff` `.diff` with `base_dir`, `strip: 1`, create/delete, opt-in `fuzz`, `ignore_crlf`, `ignore_whitespace`, and `detect_already_applied` |
| **[08 — Container Entrypoint](examples/08-container-entrypoint.md)** | Docker/container PID 1 entrypoint wrapper (`compose.yaml`) with `PATCHNG_DISABLE` rollback |
| **[09 — Binary Patching](examples/09-binary-patching.md)** | `expected_sha256` guard, `replace_hex`, `replace_bytes` (with `pad_byte: 0`), `write_at`, `bsdiff` deltas, and `git_binary` patches |

All example source files are also available in the repository under [`examples/`](https://github.com/threatpatrols/patchng/tree/main/examples).
