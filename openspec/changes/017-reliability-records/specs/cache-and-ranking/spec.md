## ADDED Requirements

### Requirement: Reliability measurement recording

Measurement runs (load, soak smoke, binary smoke, SBOM regeneration,
raw-baseline comparison) SHALL be recorded in `docs/benchmark.md` and
`docs/release.md` with failures counted, and items not executed (e.g.
the 24 h soak, release tag execution) SHALL remain labelled unverified.
No code or behavior SHALL change.

#### Scenario: Unverified items stay labelled

- **WHEN** a measurement was not executed in the recorded window
- **THEN** it SHALL be recorded as unverified (e.g. 120 s soak smoke is
  NOT the 24 h soak), never reported as a verified result.
