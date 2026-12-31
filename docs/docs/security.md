# Security & Verification

`patchng` is built for production Linux hosts, `systemd` services, CI/CD pipelines, and containers where predictable file integrity, minimal attack surface, and verifiable release provenance matter.

---

## Threat Model & Safety Guarantees

- **Zero runtime dependencies**: Compiles to a single stripped `static-pie` Linux musl binary (~4 MB) with no libc/OpenSSL/shell/interpreter dependencies.
- **Out-of-band snapshots only**: Original `.orig` files and `index.json` metadata are stored exclusively in `--state-dir` (never inside webroots or application directories).
- **Per-UID `/tmp` fallback**: When `--state-dir` is omitted and neither `/var/lib/patchng` nor `$HOME/.patchng-state` is writable, `patchng` falls back to `/tmp/.patchng-state-<uid>` with `0700` permissions and verifies directory ownership and non-symlink status.
- **Safe atomic writes**: Temporary files are created with `O_EXCL` (`create_new(true)`), preserve original permissions and ownership (`mode`, `uid`, `gid`), resolve target symlinks before renaming, and fall back to in-place writes only when the parent directory is read-only.
- **Safe-by-default patch semantics**:
  - `diff` defaults to `fuzz: 0` (exact context) and rejects `..` / absolute paths in multi-file diffs.
  - `envsubst` is opt-in (`false` by default) so literal `$` tokens are never expanded unexpectedly.
  - `binary` `replace_hex` / `replace_bytes` enforce `same_length: true` by default; `git_binary` payloads and delta outputs are bounded to 128 MiB via `try_reserve_exact` and bounded reads to guard against OOM/zlib-bomb inputs.
  - `expected_sha256` verifies the clean baseline digest before mutating any target.
- **Privilege drop before `execve`**: When `--user <user[:group]|uid[:gid]>` is used, `patchng` clears supplementary groups (`setgroups`), drops GID (`setgid`), and drops UID (`setuid`) in order before calling `execve`.

!!! note "Operator-authored manifests"
    `patchng.yaml` manifests are trusted operator configuration (similar to `systemd` unit files or Ansible playbooks). Do not execute untrusted manifests with elevated privileges.

---

## Verifying Official Releases

Every official release on [GitHub Releases](https://github.com/threatpatrols/patchng/releases) is built from source on GitHub-hosted native `amd64` and `arm64` runners and ships with:

- `SHA256SUMS` — SHA-256 digests of all release assets
- `SHA256SUMS.sigstore.json` — keyless Sigstore Cosign signature bundle bound to the GitHub Actions OIDC identity
- `sbom.cdx.json` — CycloneDX Software Bill of Materials
- GitHub Build Provenance & CycloneDX SBOM attestations

```bash
VERSION="$(curl -fsSL https://api.github.com/repos/threatpatrols/patchng/releases/latest | sed -n 's/.*"tag_name": "\([^"]*\)".*/\1/p')"

curl -fsSLO "https://github.com/threatpatrols/patchng/releases/download/${VERSION}/SHA256SUMS"
curl -fsSLO "https://github.com/threatpatrols/patchng/releases/download/${VERSION}/SHA256SUMS.sigstore.json"

# 1. Verify keyless Sigstore Cosign signature on SHA256SUMS
cosign verify-blob \
  --bundle SHA256SUMS.sigstore.json \
  --certificate-identity-regexp "^https://github.com/threatpatrols/patchng/\.github/workflows/release\.yml@refs/tags/${VERSION}$" \
  --certificate-oidc-issuer "https://token.actions.githubusercontent.com" \
  SHA256SUMS

# 2. Verify downloaded binary / package checksum
sha256sum --ignore-missing -c SHA256SUMS

# 3. Optional: verify GitHub Build Provenance and SBOM attestations
gh attestation verify "patchng-${VERSION}-linux-amd64" -R threatpatrols/patchng
gh attestation verify "patchng-${VERSION}-linux-amd64" -R threatpatrols/patchng \
  --predicate-type https://cyclonedx.org/bom
```

---

## Supply-Chain Policy

- **14-day cooldown**: All dependency updates (Rust crates, GitHub Actions, Docker base images, and Python/uv docs tooling) observe a 14-day cooldown before adoption (except urgent security fixes).
- **Immutable references**: GitHub Actions are pinned to 40-character commit SHAs, Docker build images are pinned to multi-arch `@sha256:` digests, and lockfiles (`Cargo.lock`, `docs/uv.lock`) are committed.
- **Automated gates**: CI runs `cargo-deny` (RustSec advisories, license allowlist, crate sources), `actionlint`, Trivy filesystem vulnerability scans, and OSSF Scorecard via shared workflows in `threatpatrols/github-workflows-public`.

---

## Reporting a Vulnerability

Please **do not** report security vulnerabilities in public GitHub issues. Report privately via:

- **GitHub Security Advisories** (preferred): [threatpatrols/patchng/security/advisories/new](https://github.com/threatpatrols/patchng/security/advisories/new)
- **Email**: [contact@threatpatrols.com](mailto:contact@threatpatrols.com) (with `security: patchng` in the subject)
