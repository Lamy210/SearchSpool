# Tasks — SearchSpool Enhancement Roadmap

## P0: Reliability & Core Quality
- [✅] SearXNG engine-level state management (per-engine circuit breaker, routing weights)
  - ✅ Engine attribution parsing (`engine`/`engines` fields → `searxng:<engine>` source)
  - ✅ Unresponsive engine logging via `tracing::warn!`
  - ✅ Per-engine circuit breaker within SearXNG (ADR-0007) — `EngineBreakerRegistry` in `src/backend/searxng.rs`
  - ✅ Dynamic routing weights by engine reliability — `reliability_weight()` + weight-descending sort
- [✅] Search backend budget tracking (daily/monthly caps per provider) — `BudgetTracker` in `src/budget.rs`, integrated in `src/engine.rs`
- [✅] Provenance metadata enrichment (fetch time, publish date, content hash)
  - ✅ `fetched_at` and `published_date` tracked in cache and model
  - ✅ `content_hash` exposure in search results — `SearchResult.content_hash` plumbed from page cache `raw_hash` via `get_content_hash()`
- [✅] Version-aware result filtering for developer queries (implemented via `query_version()`, `rank_results_for_query_version()`, `doc_version` parameter)
- [✅] Parallel load test (30+ concurrent agent sessions) — `parallel_load_32_concurrent_searches` + `parallel_load_concurrent_fetch_and_search` in tests/integration.rs
- [✅] Security regression test suite expansion — 6 new tests: is_blocked_ip coverage, embedded credentials, non-http schemes, CGNAT/IPv6-mapped, DNS rebinding, URL hard limit

## P1: Developer Search Foundation
- [ ] Local Docs Index schema design (SQLite FTS5)
- [ ] Documentation ingestion pipeline (sitemap, llms.txt, GitHub releases)
- [ ] GitHub Issues/PR/Releases search integration
- [ ] Batch fetch & search-and-fetch MCP tools
- [ ] Research session evidence bundle format
- [ ] Agent cache sharing protocol

## P2: Advanced Search & Retrieval
- [ ] Hybrid search (BM25 + semantic) evaluation
- [ ] Small-model re-ranking benchmark
- [ ] Browser worker architecture (optional Chromium isolation)
- [ ] Semantic cache invalidation strategy
- [ ] Knowledge freshness management
- [ ] Prometheus exporter & OpenTelemetry integration

## Cross-cutting
- [ ] Update ADR-0001..0006 with enhancement decisions
- [ ] Competitor comparison matrix (Context7, Tavily, Exa, Firecrawl)
- [ ] Japanese/English search quality benchmark
- [ ] 1vCPU/1GB resource validation
