# ADR-0003: Cache + local full-text — SQLite WAL/FTS5(trigram) + Moka L1, zstd/BLAKE3

Status: accepted. Date: 2026-12-10.

## Decision

One SQLite file (WAL) stores searched results and fetched pages
(zstd-compressed text, BLAKE3 raw-hash dedup) plus an FTS5 virtual table
tokenised with `trigram`. L1 is Moka (sync, TTL 300 s, bounded entries).
Cache keys are BLAKE3 over length-prefixed canonical components; errors
are never cached.

## Rationale

- Single operable store (cache + index + stats) fits local-first ops.
- `unicode61` FTS tokenisation fails on unspaced Japanese (whole clause
  = one token); `trigram` substring matching gives ja recall with zero
  dictionary bytes. BM25 quality for English word queries is weaker —
  accepted for PoC, measured in P1 golden set.
- Tantivy+Lindera deferred: 0.x churn, ~449K-SLoC dep tree, binary-size
  unmeasured, and Lindera’s large embedded dictionaries (UniDic ≈1.3 GB,
  NEologd ≈700 MB) are disqualifying. P1 experiment = index-time Lindera
  pre-tokenisation, gated on measured ja nDCG@10 gain + size budget.

## Consequences

SQLite mutex serialises short transactions (extraction/fetch dominate
latency anyway). FTS ranking is a *fusion input*, not the primary
ranker, so trigram BM25 weaknesses are bounded.


## Addendum (2026-12-11, change 013 measurements)

`bench --fts-compare` on a 600-page mixed en/ja corpus: unicode61 is
faster per query for EN but returns zero hits for unspaced Japanese
substring queries; trigram matches everywhere. (Size/build figures
there compare a whole-cache DB against an FTS-only temp file and are
not like-for-like; the decision rests on the recall result.)
Decision: keep trigram + chunked indexing (change 012). See
docs/benchmark.md (change 013 section) for the full table.
