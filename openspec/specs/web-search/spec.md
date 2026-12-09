# Capability: web-search

## Requirements

### Requirement: Pluggable backends with attribution

The system SHALL obtain results through a `SearchBackend` trait whose
implementations preserve per-hit `source` attribution through fusion.
Configured order SHALL be: user SearXNG instances, Brave (when keyed),
DDG unofficial (only when explicitly enabled).

#### Scenario: No backend configured

- **WHEN** a search is requested and no backend is configured
- **THEN** the tool SHALL return a setup error naming the required
  configuration, and SHALL NOT return empty success or guess a public
  third-party instance.

#### Scenario: SearXNG JSON disabled

- **WHEN** a SearXNG instance answers 403 for `format=json`
- **THEN** the backend SHALL report `DisabledFormat` with guidance to
  enable JSON in server settings, and MUST NOT fall back to scraping
  that instance’s HTML.

### Requirement: Fast vs deep fan-out

Fast mode SHALL try backends sequentially and stop at the first list
yielding at least the requested count (early termination). Deep mode
SHALL query configured backends in parallel under per-backend and
overall deadlines and fuse all successful lists. The DDG backend SHALL
self-serialize in both modes and stop on blocked/rate-limited responses.

### Requirement: Ranking pipeline

Results SHALL be canonical-URL deduped, RRF-fused (k=60), signal-adjusted
(authority/version/language, capped), near-deduped (SimHash candidate +
Jaccard ≥0.80 confirmation), MMR-diversified (λ=0.7, top-30), and
domain-capped. Local FTS hits over cached pages SHALL join deep fusion
as an additional list when present.

### Requirement: Output budget

Default search output SHALL NOT exceed 1,500 estimated tokens
(conservative estimator: CJK ≈1 token/char). Snippets shrink and
lowest-ranked results drop before the budget is exceeded.

### Requirement: Typed failures, generic messages

Backend failures SHALL be classified (rate_limited, blocked,
format_disabled, auth_failed, timeout, parse_error, transport_error,
empty). Agent-visible errors SHALL NOT contain upstream response bodies
or secrets. When all backends fail, the error SHALL name each backend’s
failure kind. Failed requests SHALL count as failures in benchmarks.
