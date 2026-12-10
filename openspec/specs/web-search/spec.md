# Capability: web-search

## Purpose

Web search through pluggable, locally configured backends with
fast/deep fan-out, fusion ranking, and output-budget shaping for
coding agents.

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

#### Scenario: Fast mode stops at the first sufficient list

- **WHEN** fast mode tries a backend sequentially and it yields at
  least the requested count of results
- **THEN** the search SHALL stop there (early termination) instead of
  querying the remaining backends.

### Requirement: Ranking pipeline

Results SHALL be canonical-URL deduped, RRF-fused (k=60), signal-adjusted
(authority/version/language, capped), near-deduped (SimHash candidate +
Jaccard ≥0.80 confirmation), MMR-diversified (λ=0.7, top-30), and
domain-capped. Local FTS hits over cached pages SHALL join deep fusion
as an additional list when present.

#### Scenario: Duplicate results are collapsed before ranking

- **WHEN** backends return canonical-URL duplicates or near-duplicates
  (SimHash candidate confirmed by Jaccard at least 0.80)
- **THEN** the duplicates SHALL be collapsed in the ranking pipeline
  (canonical dedup, RRF fusion k=60, signal adjustment, near-dedup,
  MMR diversification, domain cap).

### Requirement: Output budget

Default search output SHALL NOT exceed 1,500 estimated tokens
(conservative estimator: CJK ≈1 token/char). Snippets shrink and
lowest-ranked results drop before the budget is exceeded.

#### Scenario: Lowest-ranked results drop to fit the budget

- **WHEN** ranked results would exceed the default 1,500 estimated
  tokens (conservative estimator: CJK about 1 token per character)
- **THEN** snippets SHALL shrink and the lowest-ranked results SHALL
  drop before the budget is exceeded.

### Requirement: Typed failures, generic messages

Backend failures SHALL be classified (rate_limited, blocked,
format_disabled, auth_failed, timeout, parse_error, transport_error,
empty). Agent-visible errors SHALL NOT contain upstream response bodies
or secrets. When all backends fail, the error SHALL name each backend’s
failure kind. Failed requests SHALL count as failures in benchmarks.

#### Scenario: Total backend failure names each failure kind

- **WHEN** all backends fail
- **THEN** the error SHALL name each backend's failure kind and SHALL
  NOT contain upstream response bodies or secrets.

### Requirement: Concurrency gates and backpressure (ADR-0007)

Concurrent search leaders SHALL be bounded (`search_concurrency`), each
backend SHALL have its own concurrency gate (serialized backends: 1),
and queue waits SHALL be deadline-bounded with a retryable
backpressure error instead of unbounded task pile-up. Followers waiting
on singleflight SHALL NOT consume leader slots.

#### Scenario: Excess leaders get bounded backpressure

- **WHEN** concurrent search leaders exceed `search_concurrency` and
  a queue wait would exceed its deadline
- **THEN** the search SHALL fail with a retryable backpressure error
  instead of piling up unbounded tasks, and singleflight followers
  SHALL NOT consume leader slots.

### Requirement: Adaptive ordering and early termination

Fast mode SHALL order legitimate backends by learned success rate and
EWMA latency (serialized backends always last). Deep mode SHALL be able
to terminate early once at least two backends succeeded and at least
2x the requested count of hits has been collected (backends are asked for 2x each, clamped to per-backend ceilings); the exit SHALL be
recorded in the backend trace.

#### Scenario: Fast mode prefers the learned best backend

- **WHEN** legitimate backends have learned success rates and EWMA
  latencies
- **THEN** fast mode SHALL order them by those measures, with
  serialized backends always last.

### Requirement: Query router and version-specific search

When the caller category is `general`, the engine SHALL infer a
category from the query (GitHub/Papers/Packages/Docs signals) and from
an explicit `doc_version`. An explicit `doc_version` SHALL boost
results whose title/URL contain that version and penalize results with
a different major version.

#### Scenario: An explicit doc_version boosts matching results

- **WHEN** the caller category is `general` and an explicit
  `doc_version` is given
- **THEN** results whose title/URL contain that version SHALL be
  boosted and results with a different major version penalized.

### Requirement: Hard input limits

Queries longer than `max_query_chars` (default 1000), batches over 32
queries, and URLs longer than `max_url_chars` (default 4096) SHALL be
refused with errors, never silently truncated. Caller token budgets
SHALL be clamped (search <= 8000, fetch <= 12000).

#### Scenario: Over-limit input is refused, never truncated

- **WHEN** a query exceeds `max_query_chars` (default 1000), a batch
  exceeds 32 queries, or a URL exceeds `max_url_chars`
  (default 4096)
- **THEN** the input SHALL be refused with an error, never silently
  truncated.

### Requirement: Provider fingerprint in search cache keys

Search cache keys SHALL include a fingerprint of the configured backend
set so results are never served across backend configurations.

#### Scenario: Results are not served across backend configurations

- **WHEN** the configured backend set changes
- **THEN** search cache keys SHALL differ via the provider
  fingerprint, so results are never served across backend
  configurations.

### Requirement: Policy fingerprint in search cache keys

Search cache keys SHALL include the fetch policy fingerprint and the
provider fingerprint (backend endpoints, search timeouts, cache schema
version; never secret values). Cached results fused from pages fetched
under a different policy SHALL NOT be served after reopening the same
database under a new policy.

#### Scenario: Cached results are not served under a new policy

- **WHEN** the same database is reopened under a new fetch policy
- **THEN** search cache keys (including the policy and provider
  fingerprints, never secret values) SHALL miss, so results fused
  under the different policy SHALL NOT be served.
