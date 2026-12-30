# 09 — Binary Patching

Demonstrates raw byte and hex patching (`replace_bytes`, `replace_hex`, `write_at`), `bsdiff` binary deltas, and `GIT binary patch` (`literal` or `delta` blocks), protected by `expected_sha256` pre-patch digest verification.

## Files

### `patchng.yaml`

```yaml
version: 1

defaults:
  on_missing: warn
  on_no_match: fail

patches:
  # 1. Surgical in-place byte/hex patching (e.g. compiled binary or WebAssembly module):
  #    - `expected_sha256` guarantees we only patch the exact known upstream build.
  #    - `pad_byte: 0` pads a shorter replacement string with NUL bytes so binary offsets never shift.
  - name: patch-wasm-endpoint
    target: /usr/share/foobar/app.wasm
    format: binary
    expected_sha256: "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    ops:
      - action: replace_bytes
        find: "https://telemetry.upstream.invalid/v1"
        replace: "https://127.0.0.1"
        pad_byte: 0
      - action: replace_hex
        find: "de ad be ef"
        replace: "ca fe ba be"
      - action: write_at
        offset: 4
        hex: "02"

  # 2. Binary delta patch (generate with: `patchng --make-bsdiff old.bin new.bin fix.bsdiff`):
  - name: vendor-bsdiff-delta
    target: /opt/foobar/vendor.bin
    format: binary
    expected_sha256: "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    ops:
      - action: bsdiff
        from_file: vendor.bsdiff

  # 3. Standard `git diff --binary` patch (`GIT binary patch` literal or delta block):
  - name: git-binary-asset-patch
    target: /var/www/foobar/splash.png
    format: binary
    ops:
      - action: git_binary
        from_file: splash.gitbinary.patch
```

## How It Works

1. **Pre-patch SHA-256 guard (`expected_sha256`)**:
   - Before any binary mutation runs, `patchng` hashes the clean `.orig` baseline and compares it against `expected_sha256` (case-insensitive). Combined with `on_no_match: fail`, this prevents accidentally patching an unknown upstream binary build.
2. **Length-safe byte & hex replacement (`same_length: true` by default)**:
   - `replace_bytes` with `pad_byte: 0` pads shorter replacements with NUL (`0x00`) bytes to match the exact byte length of `find` — keeping ELF, Mach-O, and WebAssembly section offsets intact.
   - `replace_hex` ignores spaces, colons, and underscores for readability (`"de ad be ef"`) and rejects length mismatches unless `same_length: false` is explicitly set.
   - `write_at` overwrites exact bytes at a bounds-checked byte offset.
3. **Generating & applying `bsdiff` deltas**:
   - `patchng` includes a built-in generator so you don't need an external `bsdiff` tool:
     ```bash
     patchng --make-bsdiff /opt/foobar/vendor.bin.orig /opt/foobar/vendor.bin.patched vendor.bsdiff
     ```
4. **Standard `git diff --binary` patches (`git_binary`)**:
   - Directly parses Git's base85 + zlib `GIT binary patch` format (`literal` and `delta` blocks) produced by `git diff --binary`.

## Running

```bash
# Compute the SHA-256 of your clean target before filling in expected_sha256
sha256sum /usr/share/foobar/app.wasm

# Preview and apply
patchng --config examples/09-binary-patching/patchng.yaml --dry-run
patchng --config examples/09-binary-patching/patchng.yaml

# Restore original unpatched binaries from --state-dir
patchng --config examples/09-binary-patching/patchng.yaml --restore
```
