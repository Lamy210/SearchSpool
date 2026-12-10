# Release runbook

## Cutting a release

1. Bump `version` in `Cargo.toml` AND the hardcoded MCP server version
   in `src/mcp.rs` (`tool_handler` version — the only other
   version-shaped literal; `cargo metadata` check in the workflow
   guards the Cargo side, keep both in sync by hand).
2. Ensure CI is green on `main` (fmt/clippy/test/audit, MSRV 1.89,
   release builds for macOS ARM64 + Linux x86_64 with bench smoke).
3. Tag and push:
   ```sh
   git tag v0.2.0        # or v0.2.0-rc.1 for a prerelease
   git push origin v0.2.0
   ```
   A tag containing `-` is automatically a GitHub prerelease
   (`--prerelease --latest=false`); `workflow_dispatch` can force it
   via the `prerelease` input.
4. The Release workflow builds stdio+http binaries for both targets,
   smoke-runs `bench` on each host arch, generates an SBOM with
   cargo-cyclonedx 0.5.10 (pinned, `--locked`), writes `SHA256SUMS`
   (binaries + SBOM), attests the checksums file with
   `actions/attest` (SHA-pinned), and publishes the GitHub Release.
5. Verify (anyone, no repo access needed):
   ```sh
   sha256sum -c SHA256SUMS
   gh attestation verify <downloaded-file> -R Lamy210/SearchSpool
   ```

Manual re-run: Actions → Release → Run workflow **from the tag ref** with an existing tag (dispatching from a branch tip makes the attestation predicate point at that branch, not the tag — build/SBOM still use the tag checkout).
Reruns overwrite assets (`--clobber`) and re-attest.

## Alpha vs formal release gates

Alpha (`v0.1.0-alpha.1` prep) exists for functional feedback; it does
not claim the formal performance/quality targets are met.

| Gate | Alpha `0.1.0-alpha.1` | Formal release |
|---|---|---|
| CI green on `main` (fmt/clippy both features/test/audit, MSRV 1.89) | required | required |
| Release workflow: both binaries × both targets, `--version` + `bench` smoke per arch | required | required |
| SBOM + `SHA256SUMS` + `actions/attest` provenance | required | required |
| Tag == `Cargo.toml` version check (workflow step) | required | required |
| All third-party Actions SHA-pinned | required | required |
| Golden set: representative live run recorded (failures counted) | recorded honestly, may be upstream-throttled | per-category ok/hit rates measured under representative conditions; deviations documented, not hidden |
| 30-agent load + task simulation live | recorded honestly | measured; failures counted |
| 24 h soak | not required | required |
| Real OpenCode MCP connection + multi-session verification | recorded if run (see benchmark.md) | required |
| Download-asset verification (`sha256sum -c`, `gh attestation verify`) on the published tag | required after publish | required |
| `docs/performance.md` claims updated from measurements only | claims check section maintained | all ✅ backed by measurements |

Publishing the alpha tag happens only after the reliability change
merges and `main` CI is green — preparation (version bump, CHANGELOG,
this table) lands in the same PR, the tag does not.

## Dependency policy

- Dependabot opens weekly PRs for Cargo and GitHub Actions. Compat =
  CI green (fmt/clippy/test/audit/MSRV) + bench smoke. The 2026-12
  Dependabot majors (checkout 4→7, download-artifact 4→8,
  upload-artifact 4→7) were verified by CI on the release-hardening
  branch and adopted directly there (superseding those PRs).
- Patch updates in `Cargo.lock` are applied by running
  `cargo update`, then the full gate suite + `cargo audit`.
- New direct dependencies need a justification note in the PR
  (maintenance/license/size) per AGENTS.md rule 6.

## Provenance model

- Build jobs: `contents: read` only. Publish job: `contents: write` +
  `id-token: write` + `attestations: write` (OIDC → short-lived
  Sigstore certificate; no long-lived signing keys).
- The attestation covers `SHA256SUMS` as subject checksums in the
  publish job (same workflow run; subjects bound by digest).
- Deferred (phase 2): per-build-job attestation if publish-job
  provenance proves confusing in practice; cosign blob bundles.

## Status

Workflow execution on a real tag is **unverified** until the first
`v*` tag is pushed (per instruction, no alpha tag has been pushed yet;
both-binary smoke verified locally 2026-12-11: stdio initialize+
tools/list and serve-http /healthz + /mcp initialize on the release
http build, version 0.1.0-alpha.1 both surfaces. SBOM generation verified locally:
`cargo cyclonedx --format json --target all --spec-version 1.5`
produces 313 components for this workspace with `--all-features` (http stack included), dev-deps excluded; verified locally 2026-12-11).
