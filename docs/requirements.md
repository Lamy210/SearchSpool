# Requirements & implementation status

Status legend: ✅ implemented+tested · 🟡 partial · ❌ not implemented ·
⚠ implemented but UNVERIFIED live. Every row names the implementing
files, acceptance test(s), and measurement (see `docs/benchmark.md`).
Unverified items are never reported as passed.

## Runtime/DX/Observability (PR-A, 2026-12-11)

| Task | Status | Implementation | Acceptance tests | Measurement |
|---|---|---|---|---|
| Shared daemon + singleton lock + graceful shutdown | ✅ | `src/daemon.rs`, serve-http lock/health/SIGTERM | unit: lock alive/stale; live smoke: start/status/health/stop + second-instance refusal | daemon lifecycle verified manually 2026-12-11 |
| Trust-boundary cache separation | 🟡 | policy_fp namespaces cache (existing); daemon is single-user by design (loopback/token) — multi-tenant separation ❌ documented in ADR-0011 | policy reopen integration test (earlier PR) | healthz reports namespace prefix |
| doctor / setup / OpenCode connection | ✅ | doctor+setup CLI ✅; OpenCode real connection verified 2026-12-11 (remote MCP to daemon `/mcp`, 1 sequential + 2 concurrent `opencode run` sessions, each executing `web_search`; daemon `searches` 0→3) | integration: doctor/setup/stats/service CLI test | live OpenCode v2.3.2 sessions recorded in `docs/benchmark.md` |
| launchd/systemd user service | ✅ generation / ⚠ load unverified | plist/unit generators + install/uninstall (0600) | unit: file contents; integration: systemd install/uninstall in temp HOME | `--load` not executed in tests |
| Observability metrics | ✅ | engine/cache/flight/backend/pool/token/RSS counters; stats CLI + cache_stats extension + /healthz | unit: percentile/RSS; integration: stats JSON shape | daemon healthz smoke |

## P0 tasks

| Task | Status | Implementation | Acceptance tests | Measurement |
|---|---|---|---|---|
| Engine-wide parallel control, per-backend rate limits, backpressure | ✅ | `src/engine.rs` search_sem(16)+backend_gates(4/1)+batch sem(8); `src/fetch.rs` fetch sem(8) | integration: coalescing under concurrency; unit: adaptive order | bench batch30 (identical+distinct) ok=30/30 |
| Strict deadlines incl. DNS/robots/HTTP/parse/DB, cancellation | 🟡 | threaded fetch deadline (DNS min(5s,rem), robots slice of same deadline, per-chunk checks); search overall deadlines; extraction timeout; DB writes awaited in spawn_blocking (bounded by busy_timeout + overall deadline). Cancellation of an already-running blocking parse cannot be forced (tokio) — caller is released, task finishes in background | integration: robots coalescing + conditional suites; unit: singleflight promotion (deadline threading code-reviewed; no dedicated slow-robots timing test) | live fetch/example.com OK; DDG live-search BLOCKED counted (1.57s) |
| Cache policy / final-URL / source integrity on hits | ✅ | `check_allowed` (literal+DNS+robots, requested AND stored final URL); canonical-integrity evict; literal filter for local-FTS fusion (`src/engine.rs`, `src/fetch.rs`, `src/cache.rs`) | integration: robots/ssrf/conditional suites | mock-server suites green |
| URL/query/batch hard limits | ✅ | `max_query_chars=1000`, `max_url_chars=4096`, batch ≤32 (engine+MCP), budget clamps search≤8000/fetch≤12000 (`src/config.rs`, `src/engine.rs`, `src/mcp.rs`) | integration: `hard_input_limits_are_enforced` | — |
| Whole-output token budget incl. metadata/errors | ✅ | search header+omission note counted (`format_results`), fetch wrapper subtracted from body budget, batch assembly cap 12k incl. headers/errors (`src/engine.rs`, `src/mcp.rs`) | unit: giant URL/title/snippet budget tests | bench extraction tokens |
| URL truncation damaging provenance | ✅ fixed | URLs are NEVER truncated in output; over-budget hits are dropped with an explicit `[+N more omitted]` note (`format_results`) | unit: `format_results_bounds_giant_url` asserts URL absent (not truncated) + omission note | — |

## P1 tasks

| Task | Status | Implementation | Acceptance tests | Measurement |
|---|---|---|---|---|
| SSRF-preserving HTTP connection pool | ✅ | pooled clients keyed (host, validated addr), pin bound at build, per-request timeout override (`src/fetch.rs`) | integration fetch suites (pool reuse across hops/requests to mock) | live fetch OK; pool-hit rate not directly instrumented ⚠ |
| Fetch + robots singleflight | ✅ | fetch_flight (canonical URL), robots_flight (origin) with drop guards (`src/engine.rs`, `src/fetch.rs`, `src/singleflight.rs`) | integration: page_hits==1, robots_hits==1 under 8-way concurrency | bench batch30 |
| Leader-cancel resilience with waiters | ✅ | sentinel + follower promotion loop (`src/singleflight.rs`) | unit: `waiting_follower_is_promoted_when_leader_cancelled` | — |
| SQLite worker / transaction / capacity eviction | 🟡 | Transactions ✅ (page+FTS atomic), capacity eviction ✅ (256MiB cap, oldest-first, throttled). Dedicated worker thread ❌ — writes offloaded via bounded `spawn_blocking`; connection mutex + busy_timeout serialise (ADR-0008 rationale) | unit: `capacity_eviction_removes_oldest_pages` | bench cache_stats sizes |
| Cache-Control / ETag / Conditional GET | ✅ | validators stored, 304 touch+serve, max-age honoured (capped), no-store never cached (`src/fetch.rs`, `src/cache.rs`, `src/engine.rs`) | integration: `conditional_get_revalidates_expired_cache`, `no_store_responses_are_not_cached` | mock-server counters |
| Provider fingerprint / fetch-dedup key separation | ✅ | search key includes fingerprint v3 (endpoints+timeouts+schema, never secrets) AND policy_fp; FETCH key (`urlutil::fetch_key`: exact path+query) separate from dedup `canonicalize`; `provider`+`policy_fp`+`vary` columns; BLADE3 raw dedup third key | unit: fingerprint sensitivity/no-secret; integration: distinct resources, same-DB policy-change reopen | — (ADR-0009/0010) |
| Adaptive fan-out / early termination | ✅ | EWMA stats, adaptive fast order (serialized always last), deep early exit (≥2 ok & ≥2×count hits with 2× over-request, traced) (`src/engine.rs`) | unit: adaptive order test. deep early-exit traced integration test (2 mock backends, count=2) | live DDG trace counted |
| Cold/Warm/L1/L2, 30-agent, live-search benchmarks | ✅ harness / 🟡 live local | bench: L1, cold-L2, batch30 identical+distinct, ja fixture, FTS, soak loop; `--live-search` counts failures. Live local SearXNG (Docker) E2E done 2026-12-11 | bench 3 runs + live CLI timings in `docs/benchmark.md` | cold live 235–291ms (localhost SearXNG), warm 18ms incl. process spawn; DDG blocked counted |

## P2 tasks

| Task | Status | Implementation | Acceptance tests | Measurement |
|---|---|---|---|---|
| Query router | ✅ | `infer_category` (GitHub/Papers/Packages/Docs signals) fills only `General` (`src/rank.rs`) | unit: `router_infers_categories` | — |
| Official APIs | 🟡 | Brave + Tavily (optional env keys) ✅; Mojeek/Exa ❌. Tavily wire shape from docs knowledge, NOT live-verified (no key) ⚠ | unit: tavily parse tests (4) | — (no live call) |
| Version-specific docs search | ✅ | `doc_version` tool/CLI param → version boost/penalty + Docs routing (`src/rank.rs`, `src/mcp.rs`, `src/main.rs`) | unit: `version_override_boosts_matching_version` | — |
| Japanese search/extraction accuracy | 🟡 | trigram FTS (ja substring), CJK bigram relevance, ja sentence splitting ✅; Lindera pre-tokenisation ❌ (dictionary size, ADR-0003); ja golden set ❌ | bench ja fixture retained=true; cache FTS ja via trigram | ja_extraction tokens 172→126→87 (fixture) |
| Shared daemon / OpenCode / distribution | 🟡 | Streamable HTTP daemon ✅ (loopback+guards); Unix-socket daemon ❌; OpenCode config+CLI snippets ✅ (README); release workflow ✅ file added, ⚠ unexecuted until first `v*` tag | HTTP smoke (evil Host 403); workflow YAML parsed | CI builds pass (stdio+http, both OS) |
| SIMD/PGO/LTO profiling decision | ✅ decided | fat-LTO + target-cpu=native measured 3 runs vs thin-LTO default: binary −7%, bench medians indistinguishable → NOT adopted (portability). SIMD via blake3/zstd/rustls internals. PGO not attempted (no hot loops identified in profiles) | bench A/B recorded in `docs/performance.md` | A: 11.2MB; B: 10.4MB; p95s overlap |

| Release hardening | 🟡 | MSRV CI job, bench smoke in release builds, SBOM (cargo-cyclonedx pinned) + SHA256SUMS + actions/attest provenance, prerelease detection, Dependabot majors adopted (checkout7/download8/upload7), Cargo.lock patches applied | CI green on this branch; SBOM generated locally (313 comps with --all-features, spec 1.5) | First-tag workflow execution unverified (docs/release.md) |

## Search Quality / Performance / Release (stacked PRs B–D)

| Task | Status | Implementation | Acceptance tests | Measurement |
|---|---|---|---|---|
| Golden dataset 110q (en70/ja40) + runner | ✅ harness / 🟡 representative rates unverified | `tests/golden/queries.jsonl`, `bench --golden` (paced, failures counted, redirect-resolved hits, per-category breakdown since change 005) | unit: parse/hit/version scoring + rate denominators | 2026-12-10 rerun (change 005): ok=36/110; docs 0/70 (brave engine empty/throttled all run), packages 15/15 hit@10 0.800, papers 15/15 hit@10 0.267 (arxiv-api ok=15), github 6/10 hit@10 0.000; see benchmark.md. Representative docs rate still unverified (upstream-bound) |
| npm/Hex/PyPI/OSV registry backends | ✅ | `src/backend/{npm,hex,pypi,osv}.rs`, deep packages fan-out | unit parse tests ×4 | Live: packages queries ok=15/15 via official APIs while web engines suspended |
| pub.dev | ❌ deferred | No official search API exists (ADR-0012); undocumented endpoint not used | — | research-verified 2026-12-10 |
| GitHub/crates deep (existing) | ✅ | unchanged | existing tests | github ok=6/10 in golden live run |

## Search Reliability (change 005, 2026-12-11)

| Task | Status | Implementation | Acceptance tests | Measurement |
|---|---|---|---|---|
| Circuit breaker + provider health | ✅ | `src/engine.rs` per-backend breaker (3 failures → open 5s, probe-failure doubling to 60s cap, half-open single probe); `BackendError::CircuitOpen`; state in `/healthz` + stats snapshots (`src/metrics.rs`) | unit: state-machine transitions (injected time); integration: `circuit_breaker_opens_after_consecutive_failures` (fail-fast, `circuit_open` trace) | daemon healthz showed `closed/0` after successes (live OpenCode run) |
| Adaptive token-bucket rates | ✅ | atomic rate: halve on upstream 429, +10% per 20-success streak to cap, per-kind floors (`src/engine.rs` `TokenBucket`) | unit: `token_bucket_adapts_down_and_recovers` | — (behavioral, unit-verified) |
| Official-API priority fallback (fast) | ✅ | fast mode: web chain empty → category registries sequentially (github; crates→npm→Hex→PyPI→OSV) before failing; deep unchanged parallel fan-out | integration: `fast_github_falls_back_to_official_api_when_web_empty` (mock empty web + mock GitHub API via `github_api_base` seam) | golden rerun recorded in benchmark.md |
| Stale-if-error search | ✅ | same cache key (policy+provider fingerprints): expired entry served marked `[stale-if-error: cached Ns ago]`, within budget (`src/cache.rs` `get_search_any`) | integration: `stale_if_error_serves_expired_search_and_fetch` | mock-verified |
| Stale-if-error fetch | ✅ | expired same-policy copy served ONLY on transient errors (timeout/transport/5xx/DNS/body-read/robots-unreachable), ≤7d old, stored URL literal-validated; explicit robots disallow never stale; must-revalidate/Vary:* rows hard-excluded (constraints persisted in DB); `private` never stored, `s-maxage` honoured; marked in tail. Eligibility = anchored producer prefixes (no substring matching); RobotsDecision distinguishes unreachable (transport classes only) vs disallowed (`src/fetch.rs`) | integration: stale fetch served; `explicit_robots_disallow_never_serves_stale`; unit: `fetch_stale_eligibility_is_anchored_and_transient_only`, robots outcome mapping incl. oversize/rebinding cases | mock-verified |
| llms.txt + OpenAPI discovery (deep docs) | ✅ | `src/backend/{llmstxt,openapi}.rs` via SSRF-guarded Fetcher (robots enforced); origin from query URL/host token; JSON spec structural parse, YAML best-effort scan | unit: parse/origin tests; integration: `deep_docs_backends_via_mock_llms_and_openapi` | mock-verified; live docs sites ⚠ |
| arXiv + OpenAlex (deep papers) | ✅ | `src/backend/{arxiv,openalex}.rs` keyless official APIs; buckets 1/3s (arXiv polite) and 5/s (OpenAlex) | unit: Atom split-parse + JSON shape tests | live papers ⚠ (upstream-dependent, see benchmark rerun) |
| Golden per-category metrics | ✅ harness | `bench --golden` prints `golden_by_category` (total/ok/ok_rate/hit@10-ok/hit@10-all/versioned) with failures in every denominator (`src/bench.rs`) | unit: `rate_str_denominators` | 2026-12-11 rerun in benchmark.md |
| FTS vs naive-scan profile | ✅ harness | `bench --bigdb` prints `fts_profile` (FTS5 p50 vs decompress-scan of all pages + hit counts); OSS comparison note in `docs/research.md` | bench bigdb section | 100MB run in benchmark.md |
| Release workflow SHA pinning | ✅ file | every third-party Action pinned to full SHA in ci.yml+release.yml (attest pin unchanged); rust-toolchain steps carry explicit `toolchain:` (SHA ref cannot encode it) | YAML parsed (ruby psych); tag↔version + bench-smoke steps unchanged | first-tag execution still unverified until alpha tag |
| Alpha prep `0.1.0-alpha.1` | 🟡 prep only | version bump (+MCP server version), `CHANGELOG.md`, alpha-vs-formal gate table (`docs/release.md`), claims check (`docs/performance.md`) | `cargo test` green at bumped version | tag/publish only after merge + green main CI (not done by design) |

## Intelligent Planner (change 006, 2026-12-10)

| Task | Status | Implementation | Acceptance tests | Measurement |
|---|---|---|---|---|
| Rule-based planner (intent/freshness/exact/version) | ✅ | `src/planner.rs`: Context7-style strong-version rules, freshness cues, exactness (quotes/error codes/`::`), EN/JA expansion table, decomposition (vs/;/and-entity), mode budgets Fast1/Balanced2/Deep3/Research4 | unit: version rules, signals, decomposition, expansions | golden rerun in benchmark.md |
| Mode tiers Balanced/Research | ✅ | `Mode` additive variants (fast/deep unchanged); deep fan-out shared, planner budget differs | integration: `deep_planner_decomposes_compound_query` | — |
| Deep subquery fan-out + RRF fusion | ✅ | wrapper executes original + supplementary subqueries via inner, fuses, caches under original key; exact queries never decompose | integration above (trace `planner:subqueries=N`) | golden rerun |
| Local FTS fallback | ✅ | total web failure + no stale entry → policy-checked fresh FTS pages, marked `[local-fts-fallback]` | integration: `local_fts_fallback_when_web_backends_dead`; freshness suppresses search stale (`fresh_query_never_serves_stale_search`) | mock-verified |
| BM25F title weights | ✅ | `bm25(pages_fts, 0.0, 2.0, 1.0)` in `search_pages` | unit: `fts_title_match_outranks_body_match` | fixture-only direction check; corpus sweep pending |

## Search Engines (change 008, 2026-12-10)

| Task | Status | Implementation | Acceptance tests | Measurement |
|---|---|---|---|---|
| Mwmbl backend (keyless, opt-in) | ✅ anonymous live-verified / ⚠ keyed path unverified | `src/backend/mwmbl.rs`, bucket 1/s; registered only on `SEARCHSPOOL_ENABLE_MWMBL=1` or key (1,000 req/mo anonymous quota) | unit parse | live CLI smoke ok (benchmark.md) |
| Mojeek backend (keyed) | 🟡 parse-verified | `src/backend/mojeek.rs`, env key; Startup ≤1h cache constraint documented | unit parse | ⚠ no key in dev env |
| Marginalia backend (own-key only) | 🟡 parse-verified | `src/backend/marginalia.rs`, env key; shared `public` key never shipped (CC-BY-NC-SA on free-key data) | unit parse | ⚠ no key in dev env |
| Brave cache-ToS caveat | ⚠ documented | transient-only storage vs persistent cache — operator responsibility | — | research.md note |

## Tor Transport (change 010, 2026-12-10)

| Task | Status | Implementation | Acceptance tests | Measurement |
|---|---|---|---|---|
| Opt-in SOCKS5H fetcher, fail-closed | ✅ fail-closed paths | `src/fetch.rs` TorState + tor_client (Proxy::all, no resolve/pin, no local DNS incl. fresh-cache revalidation); `SEARCHSPOOL_TOR_SOCKS5H` strict loopback validation | unit: `tor_proxy_validation_rules`; integration: `tor_mode_fails_closed_never_direct`, `tor_invalid_config_refuses_all_fetches`, `tor_fresh_cache_serves_without_local_dns`, `tor_mode_refuses_literal_private` | fail-closed + success-path mock-verified via fake SOCKS5H server (domain-form CONNECT asserted); live tor daemon ⚠ operator-side |
| Cache segregation | ✅ | tor setting in policy fingerprint (cache.rs) | unit: `policy_fingerprint_separates_tor_mode` + existing policy-reopen integration | — |
| Doctor surfacing | ✅ | tor validity row in doctor | doctor CLI integration (existing) | — |
| Automated onion search | ❌ by policy | Ahmia/peer terms prohibit scraping without permission (research.md); user-initiated onion `web_fetch` only | — | ADR-0015 |

## Functional requirements (summary)

Web search with ranked/deduped/attributed results ✅ · batch search with
coalescing + ordered results ✅ · fetch to clean text with query-relevant
sections + offset paging ✅ · category/version-aware ranking ✅ ·
ja/en CJK handling (basic, see above) 🟡 · multi-backend fusion with
attribution ✅ · local FTS fusion list ✅ · Streamable HTTP daemon 🟡 ·
CLI ✅ · env-only config ✅.

## Performance targets status

See `docs/performance.md` (measured table). Headline: idle RSS ~10MB ✅ ·
cache P95 (L1 <0.05ms, cold L2 ≤0.04ms) ✅ local · fast-search P95 🟡 verified against LOCAL SearXNG only (cold 235–291ms); WAN/Brave/Tavily unverified · output ≤1500tok
default ✅ by construction+tests · token reduction 96.6% fixture ✅ ·
nDCG 🟡 synthetic only · 24h soak ❌ not run · ¥0 mandatory cost ✅.
