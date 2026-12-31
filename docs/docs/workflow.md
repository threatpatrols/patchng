# How It Works (Architecture & Lifecycle)

`patchng` is designed around a single invariant: **every patch run starts from a clean, out-of-band original baseline**, never by re-patching an already-modified file and never by leaving `.orig` or `.rej` files next to your targets.

---

## 1. Execution Pipeline

```mermaid
flowchart TD
    A[Load CLI & Env Vars] --> EARLY{--status or<br/>--make-bsdiff?}
    EARLY -- Yes --> EXIT0[Run & Exit 0]
    EARLY -- No --> B{--restore or PATCHNG_DISABLE=1?}
    B -- Yes --> R[Restore all entries from StateStore]
    R --> E
    B -- No --> C[Discover & Merge Manifests<br/>single file or conf.d/*.yaml]
    C --> D[Evaluate when Guards &<br/>Resolve Targets / Globs]
    D --> S[Read Clean Baseline from StateStore<br/>or Snapshot Original .orig]
    S --> H{expected_sha256<br/>matches baseline?}
    H -- No --> F[Apply on_no_match Policy<br/>skip / warn / fail]
    H -- Yes --> P[Apply Chained Patchers in Memory<br/>html / json / yaml / toml / text / diff / binary / overlay]
    P --> DRY{--dry-run or --check?}
    DRY -- Yes --> DIFF[Print Unified Diff if --diff<br/>Check Removed Targets for Restore<br/>No Disk Writes]
    DIFF --> CHK{--check & drift?}
    CHK -- Yes --> EXIT2[Exit 2]
    CHK -- No --> E
    DRY -- No --> W[Atomic Write + Mode/UID/GID Preservation<br/>+ .gz/.br Sibling Policy]
    W --> AUTO[Auto-Restore Targets Removed<br/>from Current Manifest]
    AUTO --> E{-- CMD provided?}
    E -- Yes --> PRIV[Drop Privileges if --user<br/>setgroups -> setgid -> setuid]
    PRIV --> EXEC[execve CMD]
    E -- No --> EXIT[Exit 0]
```

---

## 2. Out-of-Band State Store (`--state-dir`)

Before modifying any target file for the first time, `patchng` records an untouched `.orig` snapshot along with its file mode, `uid`/`gid`, existence flag, and SHA-256 digests in `--state-dir/index.json`.

If `--state-dir` is not explicitly set, `patchng` probes in order:

1. `/var/lib/patchng`
2. `$HOME/.patchng-state`
3. `/tmp/.patchng-state-<uid>` (created `0700`, verified non-symlink and owned by the current UID)

On every subsequent run, `patchng` loads the clean `.orig` baseline from `--state-dir` and replays the manifest rules in memory before writing the final output once. If an upstream package upgrade (`apt`/`dnf`) modified a tracked file on disk out-of-band (matching neither `last_patched_sha256` nor `orig_sha256`), `patchng` automatically refreshes the `.orig` snapshot from the new upstream file and re-applies your rules cleanly on top of it. This provides three core guarantees:

1. **Idempotent re-runs**: Re-running `patchng` across service restarts, configuration management runs, or reboots never double-injects HTML tags or fails unified diffs against already-patched lines.
2. **Clean rollback & automatic rule-removal restore**:
   - Removing a rule from `patchng.yaml` automatically restores the previously patched target on the next run.
   - Running `--restore` or setting `PATCHNG_DISABLE=1` restores every snapshotted file, deletes files newly created by `overlay` or `diff`, and recreates files deleted by `diff`.
3. **Zero sidecar leakage**: No `.orig` or `.rej` files are ever created in target directories or public webroots.

!!! warning "State Directory Placement Guidelines"
    - **Multi-app hosts / `systemd`**: Give each independent manifest its own state directory (e.g., `--state-dir /var/lib/patchng/<app>`) so rule-removal auto-restore stays scoped to that application.
    - **Avoid `tmpfs` (such as a `tmpfs`-mounted `/tmp`)**: If `/tmp` is wiped across a reboot while target files persist, losing snapshots causes `patchng` to treat already-patched files as the new originals.
    - **Containers**: Keep `--state-dir` on the container's writable rootfs (not a persistent host bind mount) so recreating a container from a newer upstream image starts cleanly and snapshots the new upstream files.

---

## 3. Atomic Writes & Metadata Preservation

When writing patched bytes to disk:

- Symlinks are resolved to their real target path before writing.
- `patchng` writes to a sibling temporary file created with `O_EXCL`, applies the original file's permissions (`mode`) and ownership (`uid`/`gid` when permitted), and atomically renames it into place.
- If the parent directory is not writable (for example, a read-only directory containing a writable bind-mounted file), `patchng` falls back safely to an in-place write.

---

## 4. Compressed Sibling Handling (`.gz` / `.br`)

Web servers such as Nginx and Caddy frequently serve pre-compressed `<file>.gz` and `<file>.br` siblings alongside static assets. If `<file>` is patched without updating its compressed siblings, clients receive stale upstream content.

`compressed_siblings` handles this automatically whenever a target changes or is restored:

- `remove` *(default)* — removes `<target>.gz` and `<target>.br`.
- `recompress` — regenerates existing `<target>.gz` and `<target>.br` files in-process using pure-Rust `flate2` and `brotli`.
- `ignore` — leaves compressed siblings untouched.

---

## 5. Privilege Drop & `execve` Handoff

When invoked with `-- CMD [ARGS...]`:

1. If `--user <user[:group]|uid[:gid]>` (or `PATCHNG_USER`) is set, `patchng` resolves the target UID/GID (supporting both `/etc/passwd`/`/etc/group` names and numeric IDs), resets supplementary groups (`setgroups(&[gid])`), sets GID (`setgid`), and sets UID (`setuid`).
2. `patchng` replaces its own process image via `execve` — leaving no parent wrapper process, preserving signal delivery (such as `SIGTERM`/`SIGHUP`), and returning `CMD`'s exit status directly.
