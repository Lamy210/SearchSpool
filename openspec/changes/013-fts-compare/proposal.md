# Change 013: FTS tokenizer comparison bench (trigram vs unicode61 vs naive)

## Why

Docs/perf decisions (ADR-0003) chose trigram over unicode61 on
reasoning, not measurement. This change measures index build time,
query latency, index size, and en/ja substring recall for trigram,
unicode61, and decompress-scan on one identical corpus — evidence
before any tokenizer change. Lindera (dictionary size) and Tantivy
(dep churn/MSRV) remain research-documented rejects, unmeasured ⚠.

## What changes

- `bench --fts-compare`: builds a deterministic mixed en/ja corpus
  (600 synthetic pages) into (a) the engine cache (trigram, chunked),
  (b) a temp unicode61 FTS5 DB, (c) naive scan baseline; reports
  build ms, index bytes (page_count*page_size), query p50/p95 per
  tokenizer, and hits for en-substring + ja-substring queries.
- No production tokenizer change in this change; results recorded in
  docs/benchmark.md and fed into a follow-up ADR note if a switch is
  justified.

## Non-goals

Lindera/Tantivy PoCs (dependency/MSRV conflicts, research.md);
changing the shipped tokenizer without measurements.
