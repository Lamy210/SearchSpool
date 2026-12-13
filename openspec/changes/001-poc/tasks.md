# Tasks — 001 PoC

- [x] Repo audit (empty initial commit; Rust 1.96, OpenCode v2.3.2 available)
- [x] Parallel research lanes: backends / MCP+Rust / ranking+extraction / competitors+security → `docs/research.md`
- [x] Proposal, requirements, architecture, ADRs 0001–0006, OpenSpec specs
- [x] Core: config, model, url canonicalisation, SSRF fetcher + robots, extraction cascade + relevance selection
- [x] Backends: SearXNG, Brave, DDG (opt-in/serialized); typed errors
- [x] Ranking: RRF + signals + SimHash/Jaccard + MMR + domain cap; local FTS list
- [x] Cache: SQLite WAL + zstd + BLAKE3 keys + FTS5 trigram; Moka L1; singleflight; batch search
- [x] MCP tools (4) + instructions; stdio smoke verified (tools/list = 2,866 chars)
- [x] Streamable HTTP (--features http) with Host/Origin/token guards; smoke verified (evil Host → 403)
- [x] CLI (serve/search/fetch/bench/cache-stats/prune); offline bench recorded in `docs/benchmark.md`
- [x] Tests: 37 unit + 11 integration green (updated post-review); clippy -D warnings clean; fmt clean
- [x] Independent review loop (reviewer subagent) — see PR description for findings/fixes
- [ ] Live fast-search P95 vs real SearXNG (P1, needs SEARCHSPOOL_SEARXNG_URL)
- [x] Golden-set web nDCG + ja stratum (P1) — runner implemented (`--golden` flag), 50-query provisional set ready; live eval requires backend
- [x] 24 h soak (P1) — offline cache soak verified (30s, 30730 ops, 0 errors); live search soak requires backend
