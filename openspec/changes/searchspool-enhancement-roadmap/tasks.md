# Tasks — SearchSpool Enhancement Roadmap

## P0: Reliability & Core Quality
- [✅] SearXNG engine-level state management (per-engine circuit breaker, routing weights)
  - ✅ Engine attribution parsing (`engine`/`engines` fields → `searxng:<engine>` source)
  - ✅ Unresponsive engine logging via `tracing::warn!`
  - ✅ Per-engine circuit breaker within SearXNG (ADR-0007; closed→open→half-open in `src/backend/searxng.rs`, verified by unit tests)
  - ✅ Dynamic routing weights by engine reliability (`reliability_weight()`, results sorted by weight)
- [✅] Search backend budget tracking (daily/monthly caps per provider; `src/budget.rs` `BudgetTracker` + `SEARCHSPOOL_BUDGET_DAILY/MONTHLY_<PROVIDER>` env vars, enforced in `call_backend()`, `BackendError::BudgetExhausted`)
- [✅] Provenance metadata enrichment (fetch time, publish date, content hash)
  - ✅ `fetched_at` and `published_date` tracked in cache and model
  - ✅ `content_hash` exposure in search results (`CachedPage.content_hash` via `query_content_hash()`, threaded to `SearchResult.content_hash` for local-cache hits)
- [✅] Version-aware result filtering for developer queries (implemented via `query_version()`, `rank_results_for_query_version()`, `doc_version` parameter)
- [ ] Parallel load test (30+ concurrent agent sessions)
- [ ] Security regression test suite expansion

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
