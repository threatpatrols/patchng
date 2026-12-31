# Security Policy

## Supported Versions

Security fixes are applied to the latest minor release on `main`:

| Version | Supported |
| --- | --- |
| `0.2.x` | Yes |

## Reporting a Vulnerability

If you discover a security vulnerability in `patchng`, **please do not open a public GitHub issue**.

Instead, report it privately using one of the following channels:

- **GitHub Security Advisories** (preferred): [Report a vulnerability privately](https://github.com/threatpatrols/patchng/security/advisories/new)
- **Email**: [contact@threatpatrols.com](mailto:contact@threatpatrols.com) (with `security: patchng` in the subject)

Please include:
- A description of the vulnerability and potential impact
- Minimal reproduction steps or manifest/input files
- Affected `patchng` version and environment (`patchng --version`, OS/arch)

We aim to acknowledge reports within 2 business days and coordinate a fix and disclosure timeline with you.

## Release Integrity & Verification

Every official GitHub Release of `patchng` is built from source on GitHub-hosted runners and includes:

- `SHA256SUMS` signed with keyless Sigstore Cosign (`SHA256SUMS.sigstore.json`)
- A CycloneDX SBOM (`sbom.cdx.json`)
- GitHub Build Provenance and SBOM attestations (`gh attestation verify`)

See the [Security & Verification guide](https://threatpatrols.github.io/patchng/security/) for verification commands and threat model details.
