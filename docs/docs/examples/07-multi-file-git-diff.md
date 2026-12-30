# 07 — Multi-File Git Diff

Applies a multi-file `git diff` bundle (modifying existing files, creating new files via `--- /dev/null`, and deleting files via `+++ /dev/null`) with full snapshot/rollback support, plus a tolerant single-file diff with opt-in `fuzz`, `ignore_crlf`, and `ignore_whitespace`.

## Files

### `patchng.yaml`

```yaml
version: 1

defaults:
  on_missing: warn
  on_no_match: fail
  compressed_siblings: remove

patches:
  # 1. Multi-file git diff (like `patch -d /app -p1 < upstream-fix.diff`):
  #    Modifies existing files, creates new files (--- /dev/null), and deletes
  #    removed files (+++ /dev/null) — all snapshotted and fully reversible via --restore.
  - name: upstream-bugfix-bundle
    format: diff
    base_dir: /app
    strip: 1
    from_file: upstream-fix.diff
    # Automatically skips if a newer upstream image already merged this diff
    detect_already_applied: true
    on_no_match: fail

  # 2. Single-file diff with opt-in fuzz + CRLF/whitespace tolerance:
  #    Useful when an upstream config file has Windows line endings or minor
  #    outer-context drift between releases.
  - name: tolerant-config-diff
    target: /etc/foobar/service.conf
    format: diff
    from_file: service-conf.diff
    fuzz: 1
    ignore_crlf: true
    ignore_whitespace: true
    detect_already_applied: true
    on_missing: warn
    on_no_match: warn
```

### `upstream-fix.diff`

```diff
diff --git a/src/server.js b/src/server.js
index 1234567..89abcdef 100644
--- a/src/server.js
+++ b/src/server.js
@@ -1,3 +1,3 @@
 const appName = "Foobar";
-const telemetryEnabled = true;
+const telemetryEnabled = false;
 module.exports = { appName, telemetryEnabled };
diff --git a/src/branding.js b/src/branding.js
new file mode 100644
--- /dev/null
+++ b/src/branding.js
@@ -0,0 +1,2 @@
+export const brandName = "Foobar Portal";
+export const supportUrl = "https://support.example.com";
diff --git a/src/legacy-banner.js b/src/legacy-banner.js
deleted file mode 100644
--- a/src/legacy-banner.js
+++ /dev/null
@@ -1 +0,0 @@
-export const legacyBanner = true;
```

### `service-conf.diff`

```diff
--- a/service.conf
+++ b/service.conf
@@ -1,3 +1,3 @@
 [server]
-max_clients = 64
+max_clients = 256
 keepalive = true
```

## How It Works

1. **Multi-file mode (`base_dir` + `strip: 1`)**:
   - Behaves like `patch -d /app -p1`, stripping the leading `a/` and `b/` prefixes from `git diff` headers and rejecting any path-traversal attempts (`..` or absolute paths).
   - **Modify** (`src/server.js`): snapshots the original, applies hunks atomically per file, and writes once.
   - **Create** (`src/branding.js` from `--- /dev/null`): records the file as newly created so `--restore` deletes it.
   - **Delete** (`src/legacy-banner.js` to `+++ /dev/null`): snapshots its original bytes before deleting so `--restore` recreates it verbatim.
2. **Upstream-merged detection (`detect_already_applied: true`)**:
   - If a hunk fails forward, `patchng` checks whether it matches in reverse (meaning upstream already shipped the same fix). If so, it logs an `INFO` message and skips cleanly instead of failing.
3. **Opt-in tolerance (`fuzz`, `ignore_crlf`, `ignore_whitespace`)**:
   - `fuzz` defaults to `0` (strict context). Setting `fuzz: 1` allows up to 1 leading/trailing context line per hunk to be trimmed if needed.
   - `ignore_crlf: true` normalizes LF/CRLF during matching while preserving the target file's original line-ending style.

## Running

```bash
patchng --config examples/07-multi-file-git-diff/patchng.yaml --dry-run --diff
```
