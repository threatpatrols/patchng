# 04 — Text & Unified Diff

Combines line/string transformations (`format: text`) for stylesheets, Nginx configs, or `.env` files with a strict single-file unified diff (`format: diff`) for surgical JavaScript or source-code edits.

## Files

### `patchng.yaml`

```yaml
version: 1

patches:
  # 1. Text operations (CSS, JS, nginx.conf, .env, etc.)
  - name: patch-stylesheet
    target: /app/public/assets/app.css
    format: text
    ops:
      # Literal replace (first match by default; set all: true for global)
      - action: replace
        find: "--brand-primary: #3b82f6;"
        replace: "--brand-primary: ${BRAND_COLOR:-#0f766e};"
        all: true
        envsubst: true

      # Regex replace with capture groups
      - action: regex_replace
        pattern: 'font-family:\s*"UpstreamSans"([^;]*);'
        replace: 'font-family: "Inter"$1;'
        all: true

      # Insert before/after an anchor string
      - action: insert_before
        anchor: "/* end-tokens */"
        content: "  --foobar-radius: 6px;\n"

      - action: insert_after
        anchor: ":root {"
        content: "\n  --foobar-injected: 1;"

      # Prepend/append to start/end of file
      - action: prepend
        content: "/* Patched by patchng */\n"

      - action: append
        content: "\n.upstream-watermark { display: none !important; }\n"

      # Strip matching lines (literal substring or regex: true)
      - action: remove_lines
        pattern: "^@import.*fonts\\.upstream\\.invalid"
        regex: true

  # 2. Unified diff (fails loudly if upstream context drifts when on_no_match: fail)
  - name: surgical-source-patch
    target: /app/dist/server.js
    format: diff
    on_no_match: fail
    from_file: sample.patch
```

### `sample.patch`

```diff
--- a/server.js
+++ b/server.js
@@ -1,3 +1,3 @@
 const appName = "Upstream";
-const showBanner = true;
+const showBanner = false;
 module.exports = { appName, showBanner };
```

## How It Works

- **`text` operations**: Execute sequentially in memory against the clean `.orig` snapshot:
  - `replace` performs literal substring matching (`all: false` by default, set `all: true` to replace every occurrence).
  - `regex_replace` uses Rust's RE2-style `regex` crate and supports `$1` / `${name}` capture groups.
  - `insert_before` / `insert_after` anchor on the first match of `anchor`.
  - `prepend` / `append` always succeed at the start/end of the file.
  - `remove_lines` drops any line matching a literal substring or regular expression (`regex: true`).
- **Single-file `diff`**:
  - Applies `sample.patch` atomically — if any hunk fails to match, `/app/dist/server.js` is left untouched and the exact `hunk #N (@@ ... @@)` failure is reported.
  - Setting `on_no_match: fail` ensures CI or container startup aborts loudly if an upstream release changes the surrounding lines (unless `detect_already_applied: true` detects that upstream already merged the exact change).

## Running

```bash
BRAND_COLOR="#0d9488" \
  patchng --config examples/04-text-and-diff/patchng.yaml --dry-run --diff
```
