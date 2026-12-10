# Capability: cache-and-ranking

## Purpose

Local two-level caching of searches and pages with safe keys and
capacity-bounded L2 eviction, singleflight coalescing of concurrent
identical work, and full-text search over cached pages.

## Requirements

### Requirement: Two-level cache with safe keys

Searches and pages SHALL be cached in L1 (bounded Moka) and L2 (SQLite
WAL, zstd-compressed bodies). Keys SHALL be BLAKE3 over length-prefixed
canonical components (no delimiter collisions). Errors SHALL NOT be
cached. Page re-storage with an identical BLAKE3 raw hash SHALL only
refresh expiry.

#### Scenario: Cache keys do not collide across component boundaries

- **WHEN** two cache entries differ only by where a delimiter falls
  between their canonical components (e.g. `["ab", "c"]` vs
  `["a", "bc"]`)
- **THEN** their keys SHALL differ, because keys are BLAKE3 over
  length-prefixed canonical components (no delimiter collisions).

### Requirement: Singleflight coalescing

Concurrent identical searches (across tools, batch items, or parallel
agents in one process) SHALL execute exactly one upstream fan-out;
followers receive the leader’s result or error.

#### Scenario: Concurrent identical searches share one fan-out

- **WHEN** identical searches run concurrently across tools, batch
  items, or parallel agents in one process
- **THEN** exactly one upstream fan-out SHALL execute, and followers
  SHALL receive the leader's result or error.

### Requirement: Batch search bounds

`batch_search` SHALL accept 1–32 queries, run them with bounded
concurrency (semaphore 8), and report per-query errors inline without
failing the whole batch.

#### Scenario: A failing query does not fail the whole batch

- **WHEN** `batch_search` runs 1-32 queries with bounded concurrency
  (semaphore 8) and one query fails
- **THEN** that query's error SHALL be reported inline and SHALL NOT
  fail the whole batch.

### Requirement: Local full-text over cached pages

Cached page text SHALL be indexed in FTS5 (trigram tokenisation in PoC)
and SHALL be searchable locally with BM25 ordering; local hits SHALL be
usable as a fusion input list. Japanese tokenisation quality is a known
PoC limitation tracked for a Lindera experiment (ADR-0003).

#### Scenario: Local search returns a cached page

- **WHEN** cached page text has been indexed in FTS5 and a local
  search matches it
- **THEN** the hit SHALL be returned with BM25 ordering and SHALL be
  usable as a fusion input list.

### Requirement: Honest measurement

Performance claims SHALL use identical conditions before/after, count
failures, and report accuracy (nDCG@10 / snippet recall) alongside speed.
Synthetic-corpus numbers SHALL be labelled synthetic. See
`docs/benchmark.md`.

#### Scenario: Failures are counted in measurements

- **WHEN** a performance claim is measured
- **THEN** conditions SHALL be identical before/after, failed requests
  SHALL count as failures, accuracy (nDCG@10 / snippet recall) SHALL
  be reported alongside speed, and synthetic-corpus numbers SHALL be
  labelled synthetic.

### Requirement: Capacity-bounded L2 eviction

The L2 cache SHALL enforce `cache_max_bytes`: when the DB exceeds the
cap (checked throttled on puts), the oldest pages (with FTS rows) and
searches SHALL be evicted in transactions until within cap.

#### Scenario: Oldest entries are evicted over the cap

- **WHEN** the L2 database exceeds `cache_max_bytes` (checked
  throttled on puts)
- **THEN** the oldest pages (with their FTS rows) and searches SHALL
  be evicted in transactions until the cache is within cap.

### Requirement: Transactional page writes

A page row and its FTS entry SHALL be written in one transaction.

#### Scenario: Page and FTS rows are written together

- **WHEN** a page is stored in the cache
- **THEN** its page row and FTS entry SHALL be written in one
  transaction.

### Requirement: Singleflight leader promotion

If a singleflight leader is cancelled while followers wait, exactly one
follower SHALL be promoted to re-execute; followers SHALL NOT receive
the leader's cancellation as their result while promotion is possible.

#### Scenario: A follower is promoted when the leader is cancelled

- **WHEN** a singleflight leader is cancelled while followers wait
- **THEN** exactly one follower SHALL be promoted to re-execute, and
  followers SHALL NOT receive the leader's cancellation as their
  result while promotion is possible.
