# Contributing to patchng

Thank you for your interest in contributing to `patchng`!

## Development Setup

All build, lint, and test targets run inside the pinned `rust:1.101.0-alpine` Docker image (pinned by immutable multi-arch digest in `Dockerfile` and `Makefile`), so no host Rust toolchain is required.

```bash
make fmt-check   # check rustfmt formatting
make clippy      # cargo clippy --all-targets -- -D warnings
make test        # run unit + integration tests in Docker
make build       # test + build static musl ./patchng binary
make smoke       # run end-to-end host smoke test
make info        # verify static-pie musl linkage and binary size
make docs-build  # verify Zensical docs site (--clean --strict)
```

## Design Guardrails

1. **Out-of-band state only**: Never write `.orig`, `.rej`, or backup sidecars into target directories.
2. **100% non-interactive**: Never prompt on stdin or require a TTY.
3. **Safe-by-default semantics**: Strict `fuzz: 0` in `diff`, opt-in `envsubst: false`, `same_length: true` in `binary`, and path-traversal guards on multi-file diffs.
4. **Pure Rust static musl**: Do not introduce C library dependencies (`*-sys`, OpenSSL, etc.) or dynamic shared-library linkage. Keep the release binary small (~4 MB).
5. **Dependency & supply-chain policy**: All ecosystems (Rust crates, GitHub Actions, Docker base images, Python/uv docs) follow a **14-day cooldown** and use **immutable references** (40-char commit SHAs for Actions, `@sha256:...` digests for Docker, committed lockfiles).

## Pull Requests

- Include unit tests in `src/` and/or end-to-end CLI integration tests in `tests/integration/`.
- Update `README.md`, `docs/docs/`, and `docs/docs/schema/patchng-v1.schema.json` when adding or changing manifest options or CLI flags.
- Ensure all checks in the Pre-Commit Verification Gate pass with zero warnings.

## License

By contributing to `patchng`, you agree that your contributions will be licensed under the [Apache License, Version 2.0](LICENSE).
