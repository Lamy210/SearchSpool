# ADR-0010: Policy propagation to search cache, fingerprint v2/v3, 304 contract, RFC 9309 robots

Status: accepted. Date: 2026-12-11. Refines ADR-0008/0009.

## Context

External review found: (a) search-result cache keys did not include the
fetch policy fingerprint, so FTS snippets fused under a laxer policy
era could be re-served from the *search* cache after tightening;
(b) the provider fingerprint covered only backend display names, not
endpoints/search configuration/schema; (c) 304 handling ignored
`no-store`/`no-cache`/`Vary` semantics; (d) robots communication-error
handling deviated from RFC 9309 (fail-open) without stating scope.

## Decision

- **Search cache keys include `policy_fp`** (same fingerprint stamped on
  page rows). Reopening a DB under a different posture misses search
  cache and refuses old-policy FTS fusion. Proven by an integration
  test that reopens the same DB directory under a second policy.
- **Fingerprint v3** (`searchspool-cache-v3`): backend display names
  (credential-redacted by construction) + fixed API endpoints +
  per-backend/overall search timeouts + schema version. API key VALUES
  are never included (rotation must not bust caches; verified by unit
  test). The fingerprint is a hash — safe to print in stats/logs.
- **304 contract:** `Cache-Control: no-store` on a 304 purges the stored
  copy and errors (next fetch is unconditional); `no-cache` forces
  immediate revalidation (TTL 0) on both 200 and 304 paths; new
  validators and `Vary` from a 304 update the stored row;
  `Vary: *` rows are never served and never revalidated conditionally
  (always a full fetch). Other `Vary` values are constant for our
  deterministic request headers and remain cacheable.
- **Robots (RFC 9309 §2.3.1/§2.4):** 2xx parsed+cached (≤1h);
  404/other-4xx "Unavailable" → MAY access any (allow-all; 404 cached as
  definitive, 429 allow-but-uncached as transient); 5xx/network
  "Unreachable" → MUST assume complete disallow (5xx cached 300s,
  transport errors disallow for that call only, uncached so recovery is
  immediate). Stated deviation: caching durations (≤1h / 300s vs the
  RFC's ≤24h guidance and 30-day undefined rule) are deliberately
  shorter for a user-driven fetch tool.

## Consequences

Policy tightening takes effect on the next request after restart with
no manual cache clearing. Fingerprint/schema bumps orphan old cache
entries once (miss + refetch). Sites whose robots.txt returns 401/403
are now treated as "unavailable" (allow-all) per RFC text, replacing
the earlier Google-style disallow choice.
