# Change 007: Source-aware weighted RRF + intent MMR lambda

## Why

Equal-weight RRF treats agreement between lists from the same backend
(planner subqueries!) as independent evidence, and treats an official
registry hit the same as a generic web hit inside its own category.
Both distortions are fixture-demonstrated (unit tests); corpus-level validation awaits a representative golden window.

## What changes

- `rrf_fuse_weighted`: per-list weights by dominant source + category
  (official APIs boosted inside their category, local-cache demoted),
  and diminishing returns (0.5^n per repeated same-family contribution
  to the same hit, floor 0.25) — per-hit, since planner lists are
  already-fused mixed-source rankings. Unknown sources are never diminished
  (synthetic fixtures and future backends keep plain RRF semantics).
- Intent-dependent MMR lambda in `rank_results_for_query_version`:
  version-pinned 0.9; Papers/Packages/Github 0.85; Docs/General 0.7.
- Existing `rrf_fuse` signature/behavior preserved for callers/tests.

## Non-goals

PRF/RM3 (deferred: drift risk + no representative golden to measure
against while upstream throttles); learned weights (no training data);
SPLADE/ColBERT/dense (research verdict: incompatible with constraints).
