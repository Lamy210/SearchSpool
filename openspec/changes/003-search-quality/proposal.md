# Change 003: Search quality — registry backends + golden evaluation

## Why

Packages/GitHub intent deserves first-party registry data instead of
general web results alone, and search quality needs a repeatable
110-query en/ja golden harness instead of synthetic-only nDCG.

## What changes

- New backends: npm, Hex, PyPI (exact lookup), OSV (exact vuln lookup);
  deep-mode `packages` fan-out includes them (token-bucketed).
- pub.dev deferred (no official search API; ADR-0012).
- Golden dataset `tests/golden/queries.jsonl` + `bench --golden`
  runner (hit@10 / version-match / all-attempt latency, paced).
- SearXNG brave-engine relative redirector links absolutized.
