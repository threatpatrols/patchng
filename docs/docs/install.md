# Installation & CLI Guide

`patchng` compiles to a single, statically linked Linux musl binary (~4 MB, `static-pie`, zero shared library dependencies).

---

## Pre-Built Releases

Static Linux binaries (`amd64` and `arm64`) are published on **[GitHub Releases](https://github.com/threatpatrols/patchng/releases)** in four formats alongside `SHA256SUMS`, a keyless Sigstore Cosign signature bundle (`SHA256SUMS.sigstore.json`), a CycloneDX SBOM (`sbom.cdx.json`), and GitHub Build Provenance & SBOM attestations:

| Format | Filename Pattern | Best For |
| --- | --- | --- |
| **Raw static binary** | `patchng-vX.Y.Z-linux-{amd64,arm64}` | Containers, Alpine Linux, `Dockerfile`s, quick `curl` installs |
| **Tarball** | `patchng-vX.Y.Z-linux-{amd64,arm64}.tar.gz` | Archive download with `LICENSE` and `README.md` (Linux / Alpine) |
| **Debian / Ubuntu** | `patchng_X.Y.Z_{amd64,arm64}.deb` | `dpkg -i` / `apt install` on Debian & Ubuntu hosts |
| **RPM** | `patchng-X.Y.Z-1.{x86_64,aarch64}.rpm` | `dnf` / `rpm -i` on RHEL, Rocky & Fedora |

=== "Raw Binary"

    ```bash
    VERSION="$(curl -fsSL https://api.github.com/repos/threatpatrols/patchng/releases/latest | sed -n 's/.*"tag_name": "\([^"]*\)".*/\1/p')"
    ARCH=amd64   # or arm64
    curl -fsSL "https://github.com/threatpatrols/patchng/releases/download/${VERSION}/patchng-${VERSION}-linux-${ARCH}" \
      -o /usr/local/bin/patchng
    chmod +x /usr/local/bin/patchng
    patchng --version
    ```

=== "Tarball (.tar.gz)"

    ```bash
    VERSION="$(curl -fsSL https://api.github.com/repos/threatpatrols/patchng/releases/latest | sed -n 's/.*"tag_name": "\([^"]*\)".*/\1/p')"
    ARCH=amd64   # or arm64
    curl -fsSLO "https://github.com/threatpatrols/patchng/releases/download/${VERSION}/patchng-${VERSION}-linux-${ARCH}.tar.gz"
    tar -xzf "patchng-${VERSION}-linux-${ARCH}.tar.gz"
    sudo install -m 0755 patchng /usr/local/bin/patchng
    patchng --version
    ```

=== "Debian / Ubuntu (.deb)"

    ```bash
    TAG="$(curl -fsSL https://api.github.com/repos/threatpatrols/patchng/releases/latest | sed -n 's/.*"tag_name": "\([^"]*\)".*/\1/p')"
    VERSION="${TAG#v}"
    ARCH=amd64   # or arm64
    curl -fsSLO "https://github.com/threatpatrols/patchng/releases/download/${TAG}/patchng_${VERSION}_${ARCH}.deb"
    sudo dpkg -i "patchng_${VERSION}_${ARCH}.deb"
    ```

=== "RHEL / Fedora (.rpm)"

    ```bash
    TAG="$(curl -fsSL https://api.github.com/repos/threatpatrols/patchng/releases/latest | sed -n 's/.*"tag_name": "\([^"]*\)".*/\1/p')"
    VERSION="${TAG#v}"
    ARCH=x86_64  # or aarch64
    curl -fsSLO "https://github.com/threatpatrols/patchng/releases/download/${TAG}/patchng-${VERSION}-1.${ARCH}.rpm"
    sudo rpm -i "patchng-${VERSION}-1.${ARCH}.rpm"
    ```

=== "Verify Checksum, Signature & Attestations"

    ```bash
    VERSION="$(curl -fsSL https://api.github.com/repos/threatpatrols/patchng/releases/latest | sed -n 's/.*"tag_name": "\([^"]*\)".*/\1/p')"
    curl -fsSLO "https://github.com/threatpatrols/patchng/releases/download/${VERSION}/SHA256SUMS"
    curl -fsSLO "https://github.com/threatpatrols/patchng/releases/download/${VERSION}/SHA256SUMS.sigstore.json"

    # Verify the keyless Sigstore Cosign signature on SHA256SUMS
    cosign verify-blob \
      --bundle SHA256SUMS.sigstore.json \
      --certificate-identity-regexp "^https://github.com/threatpatrols/patchng/\.github/workflows/release\.yml@refs/tags/${VERSION}$" \
      --certificate-oidc-issuer "https://token.actions.githubusercontent.com" \
      SHA256SUMS

    # Verify downloaded asset checksum(s)
    sha256sum --ignore-missing -c SHA256SUMS

    # Optional: verify GitHub Build Provenance and CycloneDX SBOM attestations
    gh attestation verify "patchng-${VERSION}-linux-amd64" -R threatpatrols/patchng
    gh attestation verify "patchng-${VERSION}-linux-amd64" -R threatpatrols/patchng \
      --predicate-type https://cyclonedx.org/bom
    ```

---

## Building from Source (Docker)

Requires Docker and `make` — no host Rust toolchain is required. All build, lint, and test targets run inside the pinned `rust:1.101.0-alpine` image:

```bash
make help            # list available targets
make build           # run unit + integration tests in Docker and export static ./patchng
make build-multiarch # build linux/amd64 + linux/arm64 binaries into ./dist/ with SHA256SUMS
make smoke           # run end-to-end host smoke test (dry-run, diff, patch, restore, execve)
make info            # inspect binary size, static linkage, and version
```

Once built, copy `./patchng` anywhere on your `PATH` (for example `/usr/local/bin/patchng`).

---

## Command Line Interface

```bash
patchng [OPTIONS] [-- CMD [ARGS...]]
```

| Flag | Env Var | Default | Purpose |
| --- | --- | --- | --- |
| `-c, --config <PATH>` | `PATCHNG_CONFIG` | Auto-discovers `./patchng.yaml`, `/etc/patchng/patchng.yaml`, `/app/patchng/patchng.yaml` | YAML patch manifest file or `conf.d/` directory of sorted `*.yaml`/`*.yml` files |
| `-d, --patch-dir <DIR>` | `PATCHNG_DIR` | Parent directory of config | Base directory for relative `from_file` and `overlay` paths |
| `--state-dir <DIR>` | `PATCHNG_STATE_DIR` | `/var/lib/patchng` (fallback `$HOME/.patchng-state`, `/tmp/.patchng-state-<uid>`) | Out-of-band snapshot storage directory |
| `--disable` | `PATCHNG_DISABLE` | `false` | Skip patching and restore any previously snapshotted targets |
| `--restore` | — | `false` | Restore all snapshotted files to their original state without applying patches |
| `--dry-run` | — | `false` | Compute patches without writing any files |
| `--check` | — | `false` | Check for pending changes without writing (exits `2` if drift detected, `0` if clean) |
| `--status` | — | `false` | Print status of all targets tracked in `--state-dir` (`<state> <target> (orig:<sha12> disk:<sha12>)`) and exit |
| `--diff` | — | `false` | Print unified diffs of changes to stderr |
| `--make-bsdiff <OLD> <NEW> <OUT>` | — | — | Generate a `.bsdiff` binary delta file from `OLD` to `NEW` and exit |
| `-u, --user <USER[:GROUP]>` | `PATCHNG_USER` | — | Drop privileges (clears supplementary groups) to named `user[:group]` or numeric `uid[:gid]` before `execve` |
| `--log-level <LEVEL>` | `PATCHNG_LOG_LEVEL` | `info` | `error`, `warn`, `info`, `debug` |

`--status` reports one of six states per tracked target: `patched` (matches last patched output), `clean` (matches original `.orig` snapshot), `drifted` (modified out-of-band on disk), `created` (newly created by `overlay`/`diff`), `deleted` (removed by `diff`), or `missing` (target absent on disk).

---

## Usage Modes

### Standalone CLI

Run directly on a Linux host, in a CI/CD pipeline, or as part of a static site build:

```bash
# Preview changes without modifying disk
patchng --config /etc/patchng/app.yaml --state-dir /var/lib/patchng/app --dry-run --diff

# Apply patches
patchng --config /etc/patchng/app.yaml --state-dir /var/lib/patchng/app

# Roll back cleanly to original files
patchng --config /etc/patchng/app.yaml --state-dir /var/lib/patchng/app --restore
```

### `conf.d` Directory Mode

Pass a directory to `--config` to load and merge all `*.yaml` / `*.yml` files in lexicographical order:

```bash
patchng --config /etc/patchng/conf.d --state-dir /var/lib/patchng/web
```

### `systemd` Wrapper with Privilege Drop

Use `patchng` in `ExecStart` to apply patches as `root` (when target files are root-owned) and immediately drop privileges via `setgroups`/`setgid`/`setuid` before `execve`'ing the service binary:

```ini
[Service]
ExecStart=/usr/local/bin/patchng \
  --config /etc/patchng/webapp.yaml \
  --state-dir /var/lib/patchng/webapp \
  --user www-data:www-data \
  -- /usr/sbin/nginx -g "daemon off;"
```

### Container Entrypoint Wrapper

In a container, `patchng` applies patches at startup and hands off PID 1 directly to the upstream command via `execve` (no lingering wrapper process):

```yaml
services:
  web:
    image: nginx:alpine
    volumes:
      - ./patchng:/usr/local/bin/patchng:ro
      - ./patchng.yaml:/etc/patchng/patchng.yaml:ro
    entrypoint: ["/usr/local/bin/patchng", "--config", "/etc/patchng/patchng.yaml", "--"]
    command: ["nginx", "-g", "daemon off;"]
```

!!! tip "Keep `--state-dir` ephemeral inside containers"
    Store `--state-dir` on the container's writable rootfs rather than a persistent host bind mount. When the container is recreated from a newer upstream image, `patchng` starts with a fresh state directory and snapshots the new upstream files cleanly.

---

## Development Targets

The repository `Makefile` wraps all build, verification, and documentation tasks:

```bash
make help            # Show available targets
make build           # Build static musl binary via Docker and export ./patchng
make build-no-cache  # Rebuild static musl binary via Docker without cache
make build-multiarch # Build static binaries for linux/amd64,linux/arm64 into ./dist/ with SHA256SUMS
make test            # Run unit and integration tests inside Docker tester stage
make clippy          # Run cargo clippy --all-targets -- -D warnings inside pinned rust-alpine container
make fmt             # Format Rust source files in-place using rustfmt
make fmt-check       # Check Rust formatting (cargo fmt --check)
make lock            # Generate or refresh Cargo.lock for reproducible builds
make smoke           # Run host smoke test against exported ./patchng binary
make info            # Show exported binary size, linkage, and version
make docs-sync       # Sync documentation dependencies (isolated uv venv)
make docs-build      # Build documentation site (zensical build --clean --strict)
make docs-serve      # Serve documentation locally with live reload
make clean           # Remove exported binary, dist/, target/, and built docs
```
