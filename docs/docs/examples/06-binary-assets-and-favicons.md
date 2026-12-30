# 06 — Binary Assets & Favicons

Replaces static binary assets (`.ico`, `.png`, `.svg`, icon sets) including fingerprinted/hashed bundler filenames (`favicon-*.png`, `logo-*.svg`) that Docker bind mounts cannot target.

## Files

### `patchng.yaml`

```yaml
version: 1

defaults:
  on_missing: warn
  on_no_match: warn
  # Automatically removes stale .gz/.br pre-compressed copies of overwritten images/SVGs
  compressed_siblings: remove

patches:
  # 1. Fixed favicon overwrite with drift protection:
  #    `only_if_exists: true` + `on_missing: fail` ensures startup fails loudly
  #    if an upstream upgrade moves or renames /app/public/favicon.ico.
  - name: favicon-ico
    format: overlay
    src: assets/favicon.ico
    dest: /app/public/favicon.ico
    only_if_exists: true
    on_missing: fail

  # 2. Hashed/fingerprinted favicon & logo overwrites (something Docker bind mounts cannot do):
  #    Overwrites every file matching the glob with a single source binary.
  - name: hashed-favicons
    format: overlay
    src: assets/favicon-32x32.png
    dest_glob: /app/public/assets/favicon-*.png
    on_missing: warn

  - name: hashed-logos
    format: overlay
    src: assets/logo.svg
    dest_glob: /app/public/assets/logo-*.svg
    on_missing: warn

  # 3. Directory-level icon-set overlay (apple-touch-icon, icon-192x192, maskable-icon, etc.):
  #    Replaces all matching files in /app/public/assets/ without creating dead paths.
  - name: icon-set-directory
    format: overlay
    src: assets/icons
    dest: /app/public/assets
    only_if_exists: true
    on_missing: warn

  # 4. Multi-tenant binary swap via dynamic `src` path (`envsubst: true` expands the path,
  #    while binary PNG/ICO bytes are copied verbatim without UTF-8 corruption):
  - name: tenant-favicon
    format: overlay
    src: "brands/${TENANT:-foobar}/favicon.ico"
    dest: /app/public/favicon.ico
    only_if_exists: true
    envsubst: true
    when:
      env_set: TENANT
```

## How It Works

1. **Drift protection (`only_if_exists: true` + `on_missing: fail`)**:
   - Instead of silently writing to a dead path when an upstream release moves `favicon.ico`, `only_if_exists: true` refuses to create missing files and triggers `on_missing`.
2. **Hashed bundler assets (`dest_glob`)**:
   - Modern front-end bundlers (Vite, Webpack, Next.js) emit hashed filenames like `favicon-3a9c1f.png` or `logo-88d0e2.svg` that change on every upstream build. `dest_glob` matches every existing file on disk and overwrites each with your branded asset while snapshotting all originals.
3. **Binary-safe `envsubst`**:
   - On `tenant-favicon`, `envsubst: true` expands `${TENANT:-foobar}` in `src` (and `dest`/`dest_glob`), while binary file payloads (`.ico`, `.png`, `.jpg`, `.webp`) are detected as non-UTF-8 and copied verbatim without corruption.
4. **Compressed sibling cleanup**:
   - `compressed_siblings: remove` removes stale `logo-*.svg.gz` or `logo-*.svg.br` copies so web servers don't serve old pre-compressed upstream logos.

## Running

```bash
# Preview which files and hashed assets would be replaced
TENANT=acme patchng --config examples/06-binary-assets-and-favicons/patchng.yaml --dry-run --diff
```
