# ADR-0013: Release provenance — SBOM via cargo-cyclonedx, attestation, prerelease detection

Status: accepted. Date: 2026-12-11.

## Context

Releases ship two binaries per OS (stdio/http flavors) for
aarch64-apple-darwin and x86_64-unknown-linux-gnu. Users need
integrity (checksums), provenance (who built this, from what source),
and an inventory of bundled dependencies (SBOM) — without new
long-lived credentials or heavyweight generator infrastructure.

Research basis: see docs/research.md §Release tooling summary in PR-D
(cargo-cyclonedx 0.5.10 active under OWASP CycloneDX org; Syft action
deferred due to third-party JS action surface; actions/attest v4 is
the first-party successor to attest-build-provenance).

## Decision

- **SBOM**: `cargo-cyclonedx` pinned (0.5.10, `--locked` install in the
  publish job only), CycloneDX JSON spec 1.5, `--target all`.
  Verified locally: 313 components (with `--all-features`), dev-dependencies excluded.
- **Checksums**: `SHA256SUMS` over binaries + SBOM, generated in the
  single publish job (one publisher per release).
- **Provenance**: `actions/attest` (SHA-pinned `1e69f48… # v4`) with
  `subject-checksums: SHA256SUMS`; publish job alone holds
  `contents: write` + `id-token: write` + `attestations: write`.
  Build jobs are `contents: read`.
- **Prerelease**: tag containing `-` (or the dispatch input) →
  `--prerelease --latest=false` via `gh` CLI (no third-party release
  action holding write tokens).
- **MSRV gate**: dedicated CI job on toolchain 1.89 asserting declared
  `rust-version == 1.89` (1.89 because rusqlite 0.43/uuid 1.29 declare it; verified against the lockfile) and `cargo check --locked --all-targets`.

## Consequences

Per-build-job provenance semantics (publish-job attestation bound by
digest) must be validated on the first real tag; if confusing, move
attest into each build job. Cosign blob signing deferred (phase 2).
First-tag execution remains unverified until a `v*` tag is pushed.
