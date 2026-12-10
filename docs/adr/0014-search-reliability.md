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
  Breaker state is in-process only and exported in metrics/health
  (kind-only names in the unauthenticated `/healthz` snapshot — full
  backend names embed instance URLs and stay on the local stats surface).
  `BackendError::Empty` (backend responded with no hits, or correctly
  declined as not-applicable) is breaker-neutral and never trips it;
  as a half-open probe it closes the circuit (reachability proven).
  An upstream 429 (`RateLimited` from the backend itself) DOES count
  as a breaker failure (and halves the bucket); local gate/bucket
  rate limiting does not. The half-open probe slot is RAII-guarded
  and generation-checked: early returns or dropped futures release it,
  a settled call's late drop cannot clear a newer probe.
- **Adaptive rate limiting**: token buckets halve their refill rate on
  upstream 429 responses and recover +10% per 20 successes up to their
  configured cap (floor = cap/10 per bucket: GitHub 1/min, crates
  0.1/s, Hex 10/min, default 1/s). No evasion: backoff is the
  compliance mechanism.
- **Official-API priority fallback**: in fast mode, if every web
  backend fails or returns nothing, category official APIs are tried
  sequentially (GitHub for `github`; crates→npm→Hex→PyPI→OSV for
  `packages`) before the query fails. Deep mode already fans out to
  them in parallel and returns partial results from any success.
- **Stale-if-error**:
  - Search: on total fan-out failure, an expired entry (at most 7 days
    old) under the SAME cache key (which includes policy fingerprint +
    provider fingerprint) is served, marked
    `[stale-if-error: cached Ns ago]`, within the token budget.
  - Fetch: on transient upstream errors only (timeout/transport/5xx/
    robots-unreachable), an expired copy stamped with the SAME policy
    fingerprint is served and marked, at most 7 days old. 4xx, explicit
    robots blocks, policy refusals and content errors never serve
    stale. Eligibility is anchored matching on our own producer
    prefixes (never substrings — origin-echoed text cannot forge it),
    and robots "unreachable" is restricted to genuine transport
    classes. Live DNS/robots revalidation is intentionally skipped on
    this path (the origin is unreachable — that is the point); safety
    rests on fingerprint equality (same posture as at fetch time, when
    full checks passed) + literal `validate_url` of the stored final
    URL. Persisted origin reuse constraints are hard exclusions
    (addendum, Lane A): rows stored with `must_revalidate`
    (`no-cache`/`must-revalidate`/`proxy-revalidate`) or `Vary: *`
    are NEVER stale-served; `private` responses are not stored at
    all (shared daemon cache), and `s-maxage` overrides `max-age`.
    By contrast a still-fresh (within-TTL) copy is NOT served
    when revalidation cannot complete — fresh serving always requires
    successful policy rechecks; only expired copies may degrade to
    marked stale.
- **Docs/papers routes**: llms.txt + OpenAPI-spec discovery backends
  (deep `docs` only, SSRF-guarded fetcher, URL/domain token required in
  query); arXiv + OpenAlex backends (deep `papers` only, keyless
  official APIs, no rate-limit evasion — pacing via existing buckets).

## Consequences

Worst-case fast-mode latency grows by the fallback chain only when
web backends already failed (bounded by per-call deadlines).
Stale serving trades freshness for availability explicitly and is
always marked in output. Breaker state resets on restart (in-process).
