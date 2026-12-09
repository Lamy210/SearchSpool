# Capability: cache-and-ranking

## Requirements

### Requirement: Two-level cache with safe keys

Searches and pages SHALL be cached in L1 (bounded Moka) and L2 (SQLite
WAL, zstd-compressed bodies). Keys SHALL be BLAKE3 over length-prefixed
canonical components (no delimiter collisions). Errors SHALL NOT be
cached. Page re-storage with an identical BLAKE3 raw hash SHALL only
refresh expiry.

### Requirement: Singleflight coalescing

Concurrent identical searches (across tools, batch items, or parallel
agents in one process) SHALL execute exactly one upstream fan-out;
followers receive the leader’s result or error.

### Requirement: Batch search bounds

`batch_search` SHALL accept 1–32 queries, run them with bounded
concurrency (semaphore 8), and report per-query errors inline without
failing the whole batch.

### Requirement: Local full-text over cached pages

Cached page text SHALL be indexed in FTS5 (trigram tokenisation in PoC)
and SHALL be searchable locally with BM25 ordering; local hits SHALL be
usable as a fusion input list. Japanese tokenisation quality is a known
PoC limitation tracked for a Lindera experiment (ADR-0003).

### Requirement: Honest measurement

Performance claims SHALL use identical conditions before/after, count
failures, and report accuracy (nDCG@10 / snippet recall) alongside speed.
Synthetic-corpus numbers SHALL be labelled synthetic. See
`docs/benchmark.md`.
