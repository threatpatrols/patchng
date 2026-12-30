# 01 — Minimal HTML

The smallest practical `patchng` setup: rebrand an upstream web UI's `index.html` by replacing its `<title>` and appending custom `<head>` tags from a companion HTML snippet file.

## Files

### `patchng.yaml`

```yaml
version: 1

patches:
  - name: sample-index-html
    target: /app/public/index.html
    format: html
    ops:
      - selector: title
        action: replace
        content: "<title>Foobar Portal</title>"
        fallback_selector: head
        fallback_action: append
      - selector: head
        action: append
        from_file: head.html
```

### `head.html`

```html
<meta name="application-name" content="Foobar Portal">
<link rel="stylesheet" href="/assets/foobar-theme.css">
```

## How It Works

1. **`replace` with fallback**: The first operation looks for an existing `<title>` element and replaces it with `<title>Foobar Portal</title>`. If the upstream `index.html` omits a `<title>` tag entirely, `fallback_selector: head` with `fallback_action: append` appends the `<title>` element cleanly inside `<head>` instead of failing.
2. **External snippet (`from_file`)**: The second operation reads `head.html` relative to the manifest's directory (`--patch-dir`) and inserts it right before `</head>`.
3. **Byte-preserving streaming**: Because the `html` engine is powered by `lol_html`, all surrounding whitespace, comments, doctypes, and `<script>` blocks remain untouched byte-for-byte.

## Running

```bash
# Preview the exact unified diff without modifying disk
patchng --config examples/01-minimal-html/patchng.yaml --dry-run --diff

# Apply the patch (snapshots /app/public/index.html to --state-dir first)
patchng --config examples/01-minimal-html/patchng.yaml

# Restore the untouched original file
patchng --config examples/01-minimal-html/patchng.yaml --restore
```
