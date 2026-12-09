# Capability: web-search

## Requirements

### Requirement: Pluggable backends with attribution

The system SHALL obtain results through a `SearchBackend` trait whose
implementations preserve per-hit `source` attribution through fusion.
Configured order SHALL be: user SearXNG instances, Brave (when keyed),
Tavily (when keyed), DDG unofficial (only when explicitly enabled).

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

### Requirement: Concurrency gates and backpressure (ADR-0007)

Concurrent search leaders SHALL be bounded (`search_concurrency`), each
backend SHALL have its own concurrency gate (serialized backends: 1),
and queue waits SHALL be deadline-bounded with a retryable
backpressure error instead of unbounded task pile-up. Followers waiting
on singleflight SHALL NOT consume leader slots.

### Requirement: Adaptive ordering and early termination

Fast mode SHALL order legitimate backends by learned success rate and
EWMA latency (serialized backends always last). Deep mode SHALL be able
to terminate early once at least two backends succeeded and at least
2x the requested count of hits has been collected (backends are asked for 2x each, clamped to per-backend ceilings); the exit SHALL be
recorded in the backend trace.

### Requirement: Query router and version-specific search

When the caller category is `general`, the engine SHALL infer a
category from the query (GitHub/Papers/Packages/Docs signals) and from
an explicit `doc_version`. An explicit `doc_version` SHALL boost
results whose title/URL contain that version and penalize results with
a different major version.

### Requirement: Hard input limits

Queries longer than `max_query_chars` (default 1000), batches over 32
queries, and URLs longer than `max_url_chars` (default 4096) SHALL be
refused with errors, never silently truncated. Caller token budgets
SHALL be clamped (search <= 8000, fetch <= 12000).

### Requirement: Provider fingerprint in search cache keys

Search cache keys SHALL include a fingerprint of the configured backend
set so results are never served across backend configurations.

### Requirement: Policy fingerprint in search cache keys

Search cache keys SHALL include the fetch policy fingerprint and the
provider fingerprint (backend endpoints, search timeouts, cache schema
version; never secret values). Cached results fused from pages fetched
under a different policy SHALL NOT be served after reopening the same
database under a new policy.

### Requirement: Official registry backends in deep packages mode

Deep searches with `packages` intent SHALL include official registry
backends (crates.io, npm, Hex, PyPI exact lookup) alongside configured
web backends, each behind its provider token bucket. OSV SHALL be
queried only as an exact package(+version, ecosystem) lookup when the
query carries an ecosystem hint, and SHALL NOT be used as free-text
search. pub.dev SHALL NOT be queried via undocumented endpoints.

### Requirement: Golden-set evaluation harness

`bench --golden <path>` SHALL evaluate a JSONL query set (en/ja,
categories, optional doc_version, expected domains) against the
configured backends, reporting success count, hit@10 over successful
queries, version-match rate, and latency over ALL attempts (failures
included and counted). Redirector result URLs SHALL be resolved
before judging hits.
