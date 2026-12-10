# Change 005: Search reliability (breakers, adaptive limits, stale-if-error, docs/papers routes)

## Why

Live measurements showed the dominant failure mode is upstream:
free engines suspend/throttle from a single egress IP (golden run
26/110 ok; 30-agent load 0/30), while official registry APIs stayed
available. SearchSpool must degrade gracefully — per-provider health,
adaptive throttling, official-API priority fallback, partial results,
and policy-safe stale serving — instead of failing whole queries.

## What changes

- Circuit breaker + provider health manager per backend (closed/open/
  half-open with single probe, exponential cooldown), exposed in
  metrics/health snapshots and traces (`circuit_open`).
- Adaptive token-bucket rates: halve on upstream 429, recover gradually
  on success streaks (floors/caps per provider kind).
- Fast-mode category fallback: when all web backends fail/return
  nothing, official registry/GitHub APIs are tried before failing.
- Stale-if-error for search (same cache key incl. policy fingerprint;
  marked in output, within budget) and fetch (expired copy served on
  transient upstream errors only; policy/literal checks retained,
  live DNS/robots revalidation skipped by design and documented).
- Docs-category deep backends: llms.txt and OpenAPI-spec discovery
  (SSRF-guarded fetcher). Papers-category deep backends: arXiv and
  OpenAlex (keyless official APIs). pub.dev remains deferred (ADR-0012).
- Golden runner: per-category success/hit aggregation.
- Release workflow: all third-party actions SHA-pinned.
- Alpha prep: version 0.1.0-alpha.1, CHANGELOG.md, gate table in
  docs/release.md (alpha vs formal release requirements).

## Non-goals

Rate-limit evasion of any kind; multi-tenant trust separation;
dedicated SQLite worker thread (unchanged from ADR-0008).
