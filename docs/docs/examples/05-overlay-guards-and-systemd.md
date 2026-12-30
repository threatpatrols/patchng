# 05 — Overlay, Guards & Systemd

Demonstrates directory and templated file overlays (`format: overlay`), conditional execution with `when` guards (`env_equals`, `env_set`, `env_not_set`, `file_exists`), strict failure policies, and wrapping a `systemd` service with privilege drop (`--user` / `PATCHNG_USER`).

## Files

### `patchng.yaml`

```yaml
version: 1

defaults:
  on_missing: warn
  on_no_match: warn
  compressed_siblings: remove

patches:
  # 1. Directory overlay: copies files from /app/patchng/assets/ into /app/public/assets/
  #    Existing files are snapshotted; newly created files are removed on --restore/--disable.
  - name: brand-assets-overlay
    format: overlay
    src: assets
    dest: /app/public/assets

  # 2. Single-file overlay with envsubst template expansion
  - name: robots-txt-overlay
    format: overlay
    src: templates/robots.txt
    dest: /app/public/robots.txt
    envsubst: true
    when:
      env_equals:
        name: ENVIRONMENT
        value: staging

  # 3. Guarded rule with strict failure policy (abort startup if patch breaks)
  - name: enforce-csp-header
    target: /etc/nginx/conf.d/default.conf
    format: text
    on_missing: fail
    on_no_match: fail
    when:
      file_exists: /etc/nginx/conf.d/default.conf
      env_not_set: SKIP_CSP_PATCH
    ops:
      - action: insert_after
        anchor: "location / {"
        content: "\n        add_header X-Frame-Options \"SAMEORIGIN\" always;"

  # 4. Feature-flagged patch enabled only when env var is non-empty
  - name: debug-banner
    target: /app/public/index.html
    format: html
    when:
      env_set: ENABLE_DEBUG_BANNER
    ops:
      - selector: body
        action: prepend
        content: '<div id="debug-banner">DEBUG MODE</div>'
```

### `templates/robots.txt`

```text
User-agent: *
Disallow: ${ROBOTS_DISALLOW:-/}
```

### `sample.service` (`systemd` Unit)

```ini
# Systemd service example: patch vendor files on start, then drop privileges and exec the daemon.
# Place patchng at /usr/local/bin/patchng and manifest/assets under /etc/patchng/foobar/.
[Unit]
Description=Foobar Sample Service (managed via patchng)
After=network-online.target

[Service]
Type=simple
# Run as root briefly so patchng can update /etc/nginx or /usr/share/foobar,
# then drop to UID:GID 1000:1000 before execve'ing the real service.
User=root
Environment=PATCHNG_USER=1000:1000
Environment=PATCHNG_STATE_DIR=/var/lib/patchng/foobar
Environment=ENVIRONMENT=staging
ExecStart=/usr/local/bin/patchng --config /etc/patchng/foobar/patchng.yaml -- /usr/bin/foobar-server --port 8080
Restart=on-failure

# Alternative pattern (if the service already runs as a non-root user that owns its files):
# ExecStartPre=/usr/local/bin/patchng --config /etc/patchng/foobar/patchng.yaml --state-dir /var/lib/patchng/foobar
# ExecStart=/usr/bin/foobar-server --port 8080

[Install]
WantedBy=multi-user.target
```

## How It Works

1. **Directory & template overlays**:
   - `brand-assets-overlay` recursively copies every file under `assets/` into `/app/public/assets/`. Overwritten files are snapshotted into `--state-dir`; newly created files are recorded so `--restore` or removing the rule deletes them cleanly.
   - `robots-txt-overlay` only runs when `ENVIRONMENT=staging`, expanding `${ROBOTS_DISALLOW:-/}` inside `templates/robots.txt`.
2. **Compound `when` guards**:
   - Every key inside `when` must be satisfied (logical AND). `enforce-csp-header` runs only if `/etc/nginx/conf.d/default.conf` exists **and** `SKIP_CSP_PATCH` is unset or empty.
   - Because `on_no_match: fail` is set, if Nginx's config no longer contains `location / {`, `patchng` exits non-zero and aborts before `execve`'ing the daemon.
3. **`systemd` privilege drop + `execve`**:
   - Starting as `User=root` lets `patchng` modify root-owned vendor files, then `PATCHNG_USER=1000:1000` calls `setgroups(&[gid])`, `setgid(gid)`, and `setuid(uid)` before replacing itself with `/usr/bin/foobar-server` via `execve` — leaving zero wrapper overhead and preserving `SIGTERM`/`SIGHUP` signal delivery.
4. **Per-service state directory**:
   - Setting `PATCHNG_STATE_DIR=/var/lib/patchng/foobar` isolates this service's snapshots so rule-removal auto-restore never interferes with other services on the same host.
