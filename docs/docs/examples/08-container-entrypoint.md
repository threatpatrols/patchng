# 08 — Container Entrypoint

Uses `patchng` as a read-only mounted PID 1 container entrypoint wrapper in Docker Compose. At container start, `patchng` applies patches against the container's rootfs and immediately replaces itself with the upstream server via `execve`.

## Files

### `compose.yaml`

```yaml
# Container entrypoint scenario: mount ./patchng/ (containing the static binary
# and patchng.yaml) read-only and wrap the upstream image's command via execve.
services:
  sample:
    image: ghcr.io/example/foobar:latest
    environment:
      PATCHNG_DISABLE: "${PATCHNG_DISABLE:-0}"
    volumes:
      - ./patchng/:/app/patchng/:ro
    entrypoint: ["/app/patchng/patchng", "--"]
    command: ["foobar-server", "--port", "8080"]
```

### `patchng.yaml`

```yaml
version: 1

defaults:
  on_missing: warn
  on_no_match: warn
  compressed_siblings: remove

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
        content: '<meta name="application-name" content="Foobar Portal">'
```

## How It Works

1. **Zero image rebuilds**: You don't need to maintain a custom `Dockerfile` fork for upstream images. Mount a host directory containing the static `patchng` binary and `patchng.yaml` read-only at `/app/patchng/`.
2. **Auto-discovery**: When `--config` is omitted, `patchng` checks `.`, `/etc/patchng/`, and `/app/patchng/` automatically for `patchng.yaml` / `patchng.yml`.
3. **True `execve` PID 1 handoff**: After patching completes, `patchng` calls `execve("foobar-server", ["--port", "8080"])`. No wrapper process remains in memory, and Docker's `SIGTERM` goes directly to `foobar-server`.
4. **Instant kill-switch (`PATCHNG_DISABLE=1`)**: Restarting the container with `PATCHNG_DISABLE=1` skips patching, restores all snapshotted files to their upstream originals, and still `execve`s `foobar-server`.
5. **Ephemeral state directory**: Because `--state-dir` is left on the container's writable rootfs (not bind-mounted from the host), pulling a newer upstream image and recreating the container starts with a clean state directory and snapshots the new upstream files automatically.

## Running

```bash
# Normal start (applies patches and execs foobar-server)
docker compose -f examples/08-container-entrypoint/compose.yaml up -d

# Temporarily bypass all patches and restore originals without editing compose.yaml
PATCHNG_DISABLE=1 docker compose -f examples/08-container-entrypoint/compose.yaml up -d
```
