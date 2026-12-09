# OpenSpec project: SearchSpool

## Purpose

Fast, lightweight, local-first Web search/fetch MCP server (Rust, single
binary) for coding agents: pluggable backends, fusion ranking, local
cache + full-text, token-budgeted extraction, SSRF-safe fetching.
Independent of the Schnee series.

## Conventions

- Normative behaviour lives in `openspec/specs/<capability>/spec.md`
  (SHALL/MUST statements). Changes land via `openspec/changes/<id>/`
  (proposal + tasks + delta specs) before implementation.
- Architectural decisions: `docs/adr/` (numbered, immutable once accepted;
  supersede with a new ADR).
- Research conclusions and measurements: `docs/research.md`,
  `docs/benchmark.md` — update in the same change as the code.
- Language: specs/design may be Japanese or English; user-facing docs
  English primary + Japanese mirror (`README.ja.md`).

## Capabilities

- `web-search` — backends, fan-out, ranking, budget shaping
- `web-fetch` — SSRF-safe fetch, robots policy, extraction, relevance paging
- `cache-and-ranking` — L1/L2 cache, singleflight, FTS, dedup/MMR signals
