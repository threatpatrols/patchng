# Troubleshooting & FAQ

Common issues and operational best practices when running `patchng` on Linux hosts, `systemd` services, CI/CD pipelines, and containers.

---

## Upstream package upgrade overwrote a patched file

**What happens**: You patched `/etc/app/config.toml`, then `apt upgrade` or `dnf upgrade` replaced it with a newer upstream version.

**How `patchng` handles it**: On the next run, `patchng` compares the on-disk file's SHA-256 against both `last_patched_sha256` and `orig_sha256` in `--state-dir/index.json`. When it sees an out-of-band change:

1. It logs `upstream change detected on <path>; refreshed .orig snapshot`.
2. It updates the clean `.orig` snapshot to the new upstream file.
3. It re-applies your manifest rules on top of the new upstream baseline.

You can inspect drift before applying with:

```bash
patchng --state-dir /var/lib/patchng/app --status
patchng --config /etc/patchng/app.yaml --state-dir /var/lib/patchng/app --check --diff
```

---

## State directory lost after reboot (`/tmp` on `tmpfs`)

**Symptom**: After a host reboot, `--restore` does nothing or `patchng` treats an already-patched file as the new original.

**Cause**: `--state-dir` was not set and fell back to `/tmp/.patchng-state-<uid>`, which was wiped on reboot because `/tmp` is mounted on `tmpfs`.

**Fix**: Always pass a persistent `--state-dir` on hosts and `systemd` units (for example `--state-dir /var/lib/patchng/<app>`). On containers, the opposite applies: keep `--state-dir` on the container's ephemeral writable rootfs so recreating the container from a newer image starts with a fresh state directory.

---

## `state dir ... is not writable; patching in place without persistent snapshots`

**Cause**: The process user cannot create or write to `--state-dir` (or any fallback directory).

**Fix**:
- Create the directory with proper ownership (`install -d -o <user> -g <group> -m 0750 /var/lib/patchng/<app>`), or
- In `systemd`, add `StateDirectory=patchng/<app>` to your `[Service]` section (or run `patchng` as `root` with `--user <service-user>` so `patchng` drops privileges before `execve`).

---

## Read-only parent directory (single-file bind mount)

**Behavior**: When a target file is writable (such as a single-file Docker bind mount) but its parent directory is read-only, atomic temp-file creation (`O_EXCL` + `rename`) is not possible. `patchng` automatically falls back to an in-place write.

---

## CI drift checks (`--check` exit codes)

Use `--check` (optionally with `--diff`) in CI pipelines or `systemd` `ExecCondition=` checks:

| Exit Code | Meaning |
| --- | --- |
| `0` | Target files already match the manifest (no changes needed) |
| `1` | Configuration error, I/O failure, or `on_missing: fail` / `on_no_match: fail` triggered |
| `2` | Drift detected — one or more targets would be patched, deleted, or restored |
| `127` | Failed to `execve` the wrapped `CMD` (e.g. binary not found) |

---

## `on_no_match: fail` after an upstream upgrade

When an upstream template or config changes structure so a CSS selector, JSON path, or unified diff hunk no longer matches:

1. Run `patchng --dry-run --diff --log-level debug` to see the exact failing op or `hunk #N (@@ ... @@)` diagnostic.
2. For HTML rules, consider adding `fallback_selector` / `fallback_action`.
3. For `diff` rules where upstream merged your fix, `detect_already_applied: true` (the default) automatically detects the reverse hunk and skips cleanly.
