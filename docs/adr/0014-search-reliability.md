# ADR-0014: Provider health, circuit breakers, adaptive limits, stale-if-error

Status: accepted. Date: 2026-12-11.

## Context

Live golden/load runs (2026-12-11) showed upstream free engines
suspending under burst from one egress IP (84/110 golden queries
empty; 30-agent load 0/30), while official registry APIs remained
available (packages 15/15). Failures must degrade to partial/official
results instead of whole-query errors, and providers must be given
breathing room (our token buckets were fixed-rate).

## Decision

- **Circuit breaker per backend** (engine.rs): 3 consecutive failures
  open the circuit for a cooldown (5s, doubling per failed probe to a
  60s cap); half-open admits exactly one probe; success closes,
  failure reopens. Open-circuit calls fail fast with a typed
  `circuit_open` error (traced, generic message — no upstream detail).
  Breaker state is in-process only and exported in metrics/health.
  `BackendError::Empty` (backend responded with no hits, or correctly
  declined as not-applicable) is breaker-neutral and never trips it;
  as a half-open probe it closes the circuit (reachability proven).
- **Adaptive rate limiting**: token buckets halve their refill rate on
  upstream 429 responses and recover +10% per 20 successes up to their
  configured cap (floors: GitHub 2/min, crates 0.2/s, Hex 10/min,
  default 1/s). No evasion: backoff is the compliance mechanism.
- **Official-API priority fallback**: in fast mode, if every web
  backend fails or returns nothing, category official APIs are tried
  sequentially (GitHub for `github`; crates→npm→Hex→PyPI→OSV for
  `packages`) before the query fails. Deep mode already fans out to
  them in parallel and returns partial results from any success.
- **Stale-if-error**:
  - Search: on total fan-out failure, an expired entry under the SAME
    cache key (which includes policy fingerprint + provider
    fingerprint) is served, marked `[stale-if-error: cached Ns ago]`,
    within the token budget.
  - Fetch: on transient upstream errors only (timeout/transport/5xx),
    an expired copy stamped with the SAME policy fingerprint is served
    and marked. 4xx, robots blocks, policy refusals and content errors
    never serve stale. Live DNS/robots revalidation is intentionally
    skipped on this path (the origin is unreachable — that is the
    point); safety rests on fingerprint equality (same posture as at
    fetch time, when full checks passed) + literal-URL validation of
    the stored final URL.
- **Docs/papers routes**: llms.txt + OpenAPI-spec discovery backends
  (deep `docs` only, SSRF-guarded fetcher, URL/domain token required in
  query); arXiv + OpenAlex backends (deep `papers` only, keyless
  official APIs, no rate-limit evasion — pacing via existing buckets).

## Consequences

Worst-case fast-mode latency grows by the fallback chain only when
web backends already failed (bounded by per-call deadlines).
Stale serving trades freshness for availability explicitly and is
always marked in output. Breaker state resets on restart (in-process).
