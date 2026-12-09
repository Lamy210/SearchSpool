# Change 001: SearchSpool PoC (v0.1.0)

## Why

Greenfield repository (initial commit only). Bootstraps the product per
`docs/proposal.md`: Rust+rmcp single binary, pluggable backends
(SearXNG/Brave/opt-in DDG), RRF+MMR ranking, SQLite cache+FTS,
cascade extraction with token budgets, SSRF-hardened fetch, stdio MCP
(default) + guarded Streamable HTTP (`--features http`), CLI, offline
bench, full docs/OpenSpec/ADR set, custom OpenCode subagents.

## What changes

New crate `searchspool` (lib + bin), `tests/integration.rs` (mock
SearXNG/HTTP server), CI workflow, docs (proposal/research/
requirements/architecture/performance/benchmark/security/roadmap),
ADRs 0001–0006, OpenSpec specs for web-search / web-fetch /
cache-and-ranking, `.opencode/agents/` (research-scout, reviewer,
search-lane, perf-lane).

## Impact

None (new project). No paid API required to build/run/test; live search
needs user-side backend config by design (ADR-0002).
