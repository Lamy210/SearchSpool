## ADDED Requirements

### Requirement: Two-level cache with safe keys

Searches and pages SHALL be cached in L1 (bounded Moka) and L2 (SQLite
WAL, zstd-compressed bodies). Keys SHALL be BLAKE3 over length-prefixed
canonical components (no delimiter collisions). Errors SHALL NOT be
cached. Page re-storage with an identical BLAKE3 raw hash SHALL only
refresh expiry.

#### Scenario: Length-prefixed keys do not collide

- **WHEN** two cache entries differ only by where a delimiter falls between their canonical components (e.g. `["ab", "c"]` vs `["a", "bc"]`)
- **THEN** their keys SHALL differ, because keys are BLAKE3 over length-prefixed canonical components (no delimiter collisions).

#### Scenario: Errors not cached; identical page only refreshes expiry

- **WHEN** a search/fetch errors, or a page is re-stored with an identical BLAKE3 raw hash
- **THEN** the error SHALL NOT be cached, and re-storage SHALL only refresh expiry.

### Requirement: Singleflight coalescing

Concurrent identical searches (across tools, batch items, or parallel
agents in one process) SHALL execute exactly one upstream fan-out;
followers receive the leader’s result or error.

#### Scenario: Concurrent identical searches share one fan-out

- **WHEN** identical searches run concurrently across tools, batch items, or parallel agents in one process
- **THEN** exactly one upstream fan-out SHALL execute, and followers SHALL receive the leader's result or error.

### Requirement: Batch search bounds

`batch_search` SHALL accept 1–32 queries, run them with bounded
concurrency (semaphore 8), and report per-query errors inline without
failing the whole batch.

#### Scenario: Per-query errors stay inline

- **WHEN** `batch_search` is called with 1–32 queries and one query fails
- **THEN** queries SHALL run with bounded concurrency (semaphore 8), and the failure SHALL be reported per-query inline without failing the whole batch.

### Requirement: Local full-text over cached pages

Cached page text SHALL be indexed in FTS5 (trigram tokenisation in PoC)
and SHALL be searchable locally with BM25 ordering; local hits SHALL be
usable as a fusion input list. Japanese tokenisation quality is a known
PoC limitation tracked for a Lindera experiment (ADR-0003).

#### Scenario: Local hits join fusion as an additional list

- **WHEN** cached page text matches a query in the FTS5 index
- **THEN** local hits SHALL be returned with BM25 ordering and SHALL be usable as a fusion input list.

### Requirement: Honest measurement

Performance claims SHALL use identical conditions before/after, count
failures, and report accuracy (nDCG@10 / snippet recall) alongside speed.
Synthetic-corpus numbers SHALL be labelled synthetic. See
`docs/benchmark.md`.

#### Scenario: Speed claims carry accuracy and count failures

- **WHEN** a performance claim is reported
- **THEN** it SHALL use identical before/after conditions, count failures (never exclude them), and report accuracy (nDCG@10 / snippet recall) alongside speed, with synthetic numbers labelled synthetic.
