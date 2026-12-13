# Tasks — SearchSpool Enhancement Roadmap

## P0: Reliability & Core Quality
- [ ] SearXNG engine-level state management (per-engine circuit breaker, routing weights)
- [ ] Search backend budget tracking (daily/monthly caps per provider)
- [ ] Provenance metadata enrichment (fetch time, publish date, content hash)
- [ ] Version-aware result filtering for developer queries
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
