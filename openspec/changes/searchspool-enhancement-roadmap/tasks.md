# Tasks — SearchSpool Enhancement Roadmap

## P0: Reliability & Core Quality
- [✅] SearXNG engine-level state management (per-engine circuit breaker, routing weights)
  - ✅ Engine attribution parsing (`engine`/`engines` fields → `searxng:<engine>` source)
  - ✅ Unresponsive engine logging via `tracing::warn!`
  - ✅ Per-engine circuit breaker within SearXNG (ADR-0007) — `EngineBreakerRegistry` with Closed/Open/HalfOpen states, exponential backoff cooldown, `MAX_TRACKED_ENGINES` (256) cap, clock-injectable tests
  - ✅ Dynamic routing weights by engine reliability — `reliability_weight()` penalized by state (HalfOpen=0.5×, Open=0.0), results sorted descending by weight, snapshotted once per response
- [✅] Search backend budget tracking (daily/monthly caps per provider)
- [✅] Provenance metadata enrichment (fetch time, publish date, content hash)
  - ✅ `fetched_at` and `published_date` tracked in cache and model
  - ✅ `content_hash` exposed in search results via `raw_hash_hex` from cache (`CachedPage` → `SearchResult`)
- [✅] Version-aware result filtering for developer queries (implemented via `query_version()`, `rank_results_for_query_version()`, `doc_version` parameter)
- [✅] Parallel load test (30+ concurrent agent sessions) — `parallel_load_32_concurrent_searches` + `parallel_load_concurrent_fetch_and_search` in tests/integration.rs
- [✅] Security regression test suite expansion — 6 new tests: is_blocked_ip coverage, embedded credentials, non-http schemes, CGNAT/IPv6-mapped, DNS rebinding, URL hard limit

## P1: Developer Search Foundation
- [✅] Local Docs Index schema design (SQLite FTS5) — `src/local_docs.rs` (`LocalDoc` struct, `ingest()`/`search()`/`init_schema()`/`sanitize_fts_query()` free fns, `schema/local_docs.sql` with unicode61 tokenizer + sync triggers). Schema init idempotent; FTS query sanitization strips operator characters.
- [✅] Documentation ingestion pipeline (sitemap, llms.txt) — `ingest_from_origin()` + `discover_urls()` in `src/local_docs.rs` (ADR-0016). Discovers via llms.txt/sitemap fallback, fetches pages through SSRF-guarded Fetcher, extracts HTML via `extract_html()`, batch-ingests into FTS5. Bounded at 64 pages per origin. GitHub releases deferred to follow-up slice.
- [✅] GitHub Issues/PR/Releases search integration — `GithubBackend` extended with `/search/issues` and `/repos/{owner}/{repo}/releases` endpoints (parallel fan-out via `tokio::join!`). Issues include repo name prefix and creation date; releases extract owner/repo from query tokens. Shared error handling via `handle_response()`. 4 new unit tests.
- [✅] Batch fetch & search-and-fetch MCP tools — `batch_fetch()` (1..16 URLs, parallel SSRF-guarded, 24k token cap) + `search_and_fetch()` (search → auto-fetch top N results) in `src/engine.rs`; MCP tool handlers + param structs (`BatchFetchParams`, `SearchAndFetchParams`) in `src/mcp.rs`. 4 tests pass.
- [✅] Research session evidence bundle format — `src/evidence.rs` (`EvidenceBundle` v1 JSON, `EvidenceItem` with provenance fields). Auto-saved via `Engine::maybe_save_evidence()` for `Mode::Research` only. ADR-0017.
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
