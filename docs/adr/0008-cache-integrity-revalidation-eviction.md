# ADR-0008: Cache integrity, conditional revalidation, capacity eviction, provider fingerprint

Status: accepted. Date: 2026-12-10.

## Decision

- **Integrity/policy on read:** a cached page is served only if its
  stored final URL still canonicalizes to its row key; otherwise the row
  (+FTS+L1) is evicted and refetched. Fresh hits re-pass full policy:
  scheme/length/literal checks, DNS re-resolution (refuse-if-any-blocked)
  and robots checks for BOTH the requested and stored final URLs.
  Local-FTS snippets fused into search results pass at least the
  literal scheme/IP policy filter.
- **Conditional revalidation:** pages store ETag/Last-Modified/provider.
  Expired rows are revalidated with conditional GET; 304 refreshes the
  TTL (honoring `Cache-Control: max-age`, capped by config) and serves
  the cached copy. `no-store` responses are never cached. Fetch and
  robots fetches are singleflight-coalesced (fetch by requested
  canonical URL, robots by origin).
- **Capacity:** L2 is size-capped (`cache_max_bytes`, default 256 MiB);
  enforcement (throttled, every 32 puts) evicts oldest pages/searches
  with their FTS rows in transactions until under cap. Page+FTS writes
  are transactional. L1 remains weighed approx-KiB bounded.
- **Provider fingerprint:** search cache keys include a hash of the
  configured backend set, so reconfiguring backends never serves stale
  cross-provider results. Page rows record `provider` (fetch origin
  kind) separately from both the fetch key (final canonical URL) and
  the raw-content dedup hash (BLAKE3).

## Rationale

Previous behaviour served cache hits with only a scheme pre-check
(review M3): a DB populated under laxer host config, tightening robots
rules, or DNS changes were all invisible to hits. Fetch-key (canonical
URL), dedup key (content hash) and provider fingerprint are three
different questions and are now stored/keyed separately.

## Residuals (documented, not hidden)

Dedicated SQLite worker thread: writes are offloaded via bounded
`spawn_blocking` and serialized by the connection mutex — a dedicated
thread was judged disproportionate churn for the measured operation
sizes (sub-ms). A shared daemon serving mutually distrustful tenants
would need per-tenant keys (out of scope, single-user tool).
