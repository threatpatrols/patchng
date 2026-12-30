# 02 — HTML DOM Rewriting

A comprehensive HTML example demonstrating all 10 CSS-selector DOM actions, `glob` matching across multiple HTML files, `fallback_selector`, opt-in `envsubst`, external snippets (`from_file`), and automatic `.gz`/`.br` sibling recompression.

## Files

### `patchng.yaml`

```yaml
version: 1

defaults:
  on_missing: warn
  on_no_match: warn
  # Recompress existing .gz/.br siblings after patching instead of deleting them
  compressed_siblings: recompress

patches:
  - name: html-all-actions
    glob: /app/public/*.html
    format: html
    ops:
      # Replace an entire element; fall back to appending inside <head> if missing
      - selector: title
        action: replace
        content: '<title data-brand="foobar">${BRAND_NAME:-Foobar}</title>'
        fallback_selector: head
        fallback_action: append
        envsubst: true

      # Inject markup at the start or end of an element
      - selector: head
        action: prepend
        content: '<meta charset="utf-8">'

      - selector: head
        action: append
        from_file: analytics.html
        envsubst: true

      # Insert sibling markup before/after a matched element
      - selector: "main#content"
        action: before
        content: '<div class="sample-banner">Staging Environment</div>'

      - selector: "main#content"
        action: after
        content: '<footer class="sample-footer">Powered by Foobar</footer>'

      # Replace inner HTML vs. HTML-escaped plain text
      - selector: "h1.brand-heading"
        action: set_text
        content: "Foobar <Safe & Escaped>"

      - selector: "div.welcome-copy"
        action: set_inner_html
        content: "<p>Welcome to <strong>Foobar</strong>.</p>"

      # Mutate or strip element attributes
      - selector: "img.logo"
        action: set_attr
        attr: src
        value: "/assets/${BRAND_SLUG:-foobar}-logo.svg"
        envsubst: true

      - selector: "script[data-telemetry]"
        action: remove_attr
        attr: integrity

      # Delete unwanted upstream elements completely
      - selector: "footer.upstream-credits"
        action: remove
```

### `analytics.html`

```html
<script defer src="https://metrics.example.com/script.js" data-site="${ANALYTICS_SITE_ID:-sample}"></script>
```

## How It Works

- **`glob: /app/public/*.html`**: Applies the same set of DOM mutations to every `.html` file in `/app/public/` in sorted order.
- **`compressed_siblings: recompress`**: If `/app/public/index.html.gz` or `/app/public/index.html.br` exist alongside the HTML files, `patchng` regenerates them in-process from the patched bytes while preserving their permissions and ownership — preventing Nginx or Caddy from serving stale pre-compressed responses.
- **Opt-in `envsubst: true`**: Only operations with `envsubst: true` expand `${VAR:-default}` references (including inside `analytics.html`), so literal `$` characters in inline JavaScript or CSS are never mangled.
- **`set_text` vs. `set_inner_html`**: `set_text` HTML-escapes `<` and `&` automatically (`Foobar &lt;Safe &amp; Escaped&gt;`), while `set_inner_html` injects raw HTML markup.

## Running

```bash
BRAND_NAME="Acme Portal" \
BRAND_SLUG="acme" \
ANALYTICS_SITE_ID="prod-42" \
  patchng --config examples/02-html-dom-rewriting/patchng.yaml --dry-run --diff
```
