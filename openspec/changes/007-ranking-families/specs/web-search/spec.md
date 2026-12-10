## ADDED Requirements

### Requirement: Source-aware weighted RRF and intent MMR lambda

`rrf_fuse_weighted` SHALL weight hits by source+category (official APIs boosted inside their category, local cache demoted) with diminishing same-family returns (0.5^n, floor 0.25; unknown sources never diminished), and MMR lambda SHALL be version-pinned 0.9, Papers/Packages/Github 0.85, Docs/General 0.7. Existing `rrf_fuse` behavior SHALL be preserved.

#### Scenario: Repeated same-family evidence diminishes

- **WHEN** the same hit receives repeated same-family contributions
- **THEN** later contributions SHALL diminish (0.5^n, floor 0.25), while unknown sources keep plain RRF semantics.
