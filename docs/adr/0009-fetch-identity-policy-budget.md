# ADR-0009: Fetch identity separation, policy fingerprint, robots RFC outcomes, hard budget guarantee

Status: accepted. Date: 2026-12-11. Refines ADR-0003/0006/0008. NOTE: the robots-outcome paragraph is superseded by ADR-0010 (RFC 9309 mapping).

## Context

External review (2026-12-11) found three correctness gaps in the
cache/budget layer:

1. The fetch cache key reused the ranking dedup canonicalization
   (trailing-slash stripping, query sorting, tracking-param removal),
   conflating distinct HTTP resources (`/docs` vs `/docs/`,
   `?ref=v1` vs `?ref=v2`) — wrong body/ETag reuse risk.
2. The token budget had a 200-token body floor, so wrapper+body could
   exceed the requested budget; the batch omission note was uncounted.
3. Cached rows carried no record of the security policy they were
   fetched under, so rows from a laxer era (e.g. allow-private) could
   fuse into search results after policy tightening.

## Decision

- **Two keys, never conflated:** `fetch_key` (HTTP identity: preserves
  path incl. trailing slash and the exact query; normalizes only
  scheme/host case, default port, fragment) keys the page cache,
  aliases and validators. `canonicalize` (dedup identity) remains only
  for search-result ranking/dedup. Raw-content BLAKE3 dedup is a third,
  separate key.
- **Policy fingerprint:** every page row stores a hash of the fetch
  posture (allow-private, respect-robots). Mismatched or legacy
  (unstamped) rows are never served — evicted and refetched under
  current policy; local-FTS fusion applies the same filter.
- **Hard whole-output budgets** (relative to the conservative estimator; real tokenizer counts vary): fetch assembles title (token-capped) →
  wrapper-accounted body → final verification passes that shrink title,
  then (last resort, explicitly marked) the Source display — the body
  floor is gone. Batch assembly reserves tokens for the omission note.
  Search results are never URL-truncated; over-budget hits are dropped
  with an explicit count (ADR-0008 amendment via round-2 fixes).
- **Robots RFC 9309 outcomes:** 200 → parsed rules (cached); 404 →
  definitive allow-all (cached); 401/403/5xx → assume complete disallow
  (cached, documented transient-overblock tradeoff); transport errors →
  fail-open for that call only, never cached (ADR-0006 deviation narrowed).

## Consequences

Existing cached rows keyed by dedup-canonical URLs miss once and are
refetched under fetch keys (one-time, correctness over hit rate).
Sites answering robots.txt 403 to bots can no longer be fetched at all
(RFC-compliant, operator-overridable via SEARCHSPOOL_RESPECT_ROBOTS=0).
