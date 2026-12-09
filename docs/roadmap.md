# Roadmap

## P0 — PoC (this release, v0.1.0)

- [x] Rust + rmcp stdio MCP server; 4 lean tools; server instructions
- [x] Backends: SearXNG (user instance), Brave (optional key), DDG unofficial (opt-in, serialized)
- [x] Ranking: RRF + signals + SimHash/Jaccard dedup + MMR + domain cap; local FTS list fusion
- [x] Cache: L1 Moka + L2 SQLite WAL (zstd, BLAKE3 keys, FTS5 trigram); singleflight; batch (≤32)
- [x] Extraction cascade (Readability ⇄ semantic article + JSON-LD rescue); relevance selection + offset paging
- [x] SSRF-hardened fetch (pinning, per-hop redirects, robots success-enforcement), prompt-injection labelling
- [x] Streamable HTTP behind `--features http` (loopback/Host/Origin/token guards)
- [x] CLI (search/fetch/bench/cache-stats/prune), offline bench, 27 tests, CI (fmt/clippy/test/audit)
- [x] Docs: proposal/research/requirements/architecture/performance/benchmark/security/roadmap/ADRs/OpenSpec, README EN+JA

## P1 — harden & measure (next)

- Golden set: 40–60 queries (en/ja × conceptual/API/version/fresh/known-item), pooled frozen HTML snapshots, qrels 0–3, must-include/exclude snippets; report extraction F1 per page-type & language; sweep RRF k, MMR λ
- Live-backend latency: real SearXNG (self-hosted) + Brave fast/deep P95; resolve the 2.5 s fast deadline vs 2 s target tension with data
- Cold-cache p95 harness; 24 h soak; working-set RSS under load
- Backends: Tavily / Exa / Mojeek as optional trait impls (respecting per-tier cache restrictions, e.g. Mojeek 1-hour); typed error mapping per provider
- Extraction A/B: `rust-trafilatura`/`rs-trafilatura` (exact crate + MSRV audit) vs dom_smoothie cascade on the golden corpus; JSON-LD/`__NEXT_DATA__` rescue widening
- Japanese FTS: Lindera pre-tokenisation experiment (index-time only) gated on ja nDCG gain + binary-size budget; no 700 MB dictionaries
- Security P1: RFC-9309-complete robots (fail-closed semantics configurable), honour `Cache-Control: no-store`, content-type sniffing hardening, rebinding test harness, parse-time budget
- Daemon spool: Unix-socket transport option; shared-daemon metrics endpoint (counters only, local); per-host rate limiting for fetch
- Release engineering: SHA256SUMS per release, SBOM (cycloneDX), `cargo vet` pools, signed tags; install scripts pinned by version

## P2 — scale & polish

- Tantivy adoption **only if** measured ja/quality gains justify dep-tree + binary cost
- MinHash/LSH corpus dedup for the local page store; cross-page passage dedup in fetch output
- PDF text extraction (separate size/page caps, after HTML path is fuzzed); `needs_render` explicit reporting stays for JS pages
- PGO build experiment (same-condition A/B only); HTTP/3 evaluation for backend clients
- Datamarking (interleaved markers) opt-in for untrusted content; canary-secret injection tests in CI
- Sigstore/SLSA provenance; reproducible builds; musl static targets for Linux x86_64
