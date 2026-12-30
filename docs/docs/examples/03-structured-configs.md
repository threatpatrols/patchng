# 03 — Structured Configs (JSON, YAML & TOML)

Declaratively mutate JSON, YAML, and TOML configuration files without shelling out to `jq`, `yq`, or fragile `sed` scripts. All three formats share the same four operations (`set`, `merge`, `append`, `delete`) and support both dot-path (`app.name`) and JSON Pointer (`/theme/accent`) syntax.

## Files

### `patchng.yaml`

```yaml
version: 1

patches:
  # 1. JSON (supports both dot-path `a.b.c` and JSON Pointer `/a/b/c`)
  - name: webmanifest-json
    target: /app/public/manifest.webmanifest
    format: json
    pretty: true
    ops:
      - action: set
        path: name
        value: "${APP_TITLE:-Foobar}"
        envsubst: true

      - action: set
        path: /theme/accent
        value: "#0055ff"
        create: true

      # RFC 7396 deep merge (null keys are deleted)
      - action: merge
        value:
          short_name: "Foobar"
          display: "standalone"
          deprecated_key: null

      - action: append
        path: categories
        value: "productivity"

      - action: delete
        path: upstream_tracking_id

  # 2. YAML
  - name: app-settings-yaml
    target: /app/config/settings.yaml
    format: yaml
    ops:
      - action: set
        path: server.public_url
        value: "https://${PUBLIC_HOST:-foobar.example.com}"
        envsubst: true

      - action: merge
        path: features
        value:
          signup: false
          sso: true

      - action: append
        path: security.allowed_origins
        value: "https://console.example.com"

      - action: delete
        path: telemetry

  # 3. TOML (format- and comment-preserving via toml_edit)
  - name: service-config-toml
    target: /etc/foobar/config.toml
    format: toml
    ops:
      - action: set
        path: app.name
        value: "Foobar"

      - action: merge
        path: limits
        value:
          max_connections: 256
          timeout_secs: 30

      - action: append
        path: auth.providers
        value: "oidc"

      - action: delete
        path: legacy.enabled
```

## How It Works

1. **JSON (`webmanifest-json`)**:
   - `pretty: true` (the default) formats output with 2-space indentation; set `pretty: false` for minified JSON.
   - `path: /theme/accent` uses JSON Pointer notation (useful when keys contain literal dots or slashes via `~1`/`~0`), and `create: true` automatically creates missing intermediate objects.
   - `merge` implements RFC 7396 JSON Merge Patch: setting `deprecated_key: null` removes that key from the target object.
2. **YAML (`app-settings-yaml`)**:
   - Supports the same path-based `set`, `merge`, `append`, and `delete` operations with opt-in `envsubst: true` expanded recursively across string values.
3. **TOML (`service-config-toml`)**:
   - Powered by `toml_edit`, so existing comments, blank lines, and table ordering in `/etc/foobar/config.toml` are preserved intact.

## Running

```bash
APP_TITLE="Acme" PUBLIC_HOST="acme.example.com" \
  patchng --config examples/03-structured-configs/patchng.yaml --dry-run --diff
```
