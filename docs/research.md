# Research (2026-12-10)

Four parallel research lanes (search backends · MCP/Rust ecosystem ·
ranking/extraction · competitors/security), web sources checked
2026-12-10. Claims marked ⚠ were not confirmed against a primary source
and must not be quoted as facts. Upstream benchmark numbers are *upstream*
numbers on *their* corpora; per `AGENTS.md` rule 5 we re-measure on our
own corpus before claiming them locally.

## Search backends

**Bottom line:** no investigated backend is simultaneously no-key +
no-Docker + contractually clean + reliable in 2026. Clean options need a
user-operated SearXNG or an API key; the only zero-config single-binary
option is unofficial DuckDuckGo HTML scraping — ToS-grey and intermittently
blocked. Hence a pluggable `Backend` trait with an explicit chain
(SearXNG → Brave → opt-in DDG), never a bundled public instance.

| Backend | Auth / cost | Output & limits | Licence / terms | Fit |
|---|---|---|---|---|
| SearXNG (user’s instance, `format=json`) | no key/fee; you run it (Docker image 271 MB measured in docs; native install exists) | JSON `{results[{url,title,content,engine,score,publishedDate}]}`. JSON **off by default** → 403 when requested; many public instances disable it | server AGPL-3.0 (~40k★); HTTP client copies no code; upstream engine ToS risk sits with the operator | best no-key backend **if** user runs it with JSON on. Never default to guessed public instances; never HTML-fallback around a deliberate JSON-disable |
| DuckDuckGo `lite`/`html` HTML (what ddgs does) | no key; single binary possible | `{title,url,snippet}`; poor-moderate IP-dependent reliability: 202 empty, 403, CAPTCHA. `ddgs` (MIT, renamed from duckduckgo-search 2025) is now a multi-engine scraper with “educational purposes only” disclaimer | DDG ToS requires “authorized” use, bans disruption; no explicit word “scraping” in fetched text; secondary sources read it as prohibiting automated use | only true zero-config option; **opt-in/experimental only**, serialized, stop-on-block. Our live test 2026-12-10: blocked ([benchmark](benchmark.md)) |
| Brave Search API | prepaid $5/1,000 req, $5 free credit/mo, 50 qps, card required (pricing page) | contractual JSON web/news/… + LLM-context endpoint | proprietary API; official MCP wrapper MIT | best legitimate optional backend; in PoC |
| Mojeek API | £2/1,000 (Startup, 5 qps, ≤10 results), card for test credit | own index, JSON | **Startup tier allows only 1-hour result caching** | optional P1; cache-TTL must respect tier |
| Bing Web Search API | **retired 2025-08-11**, no new signup (Microsoft Lifecycle) | — | replacement “Grounding with Bing” pricing ⚠ secondary-only | excluded |
| Tavily | 1,000 free credits/mo no card; basic search 1 credit, PAYG $0.008 | JSON search (+extract/map/crawl), credit by depth | proprietary API; MIT MCP wrapper | optional P1 backend |
| Exa | $10 credits/mo no card; Lite $4/1k, Auto $7/1k (≤10 results) | JSON, own index, highlights | proprietary; MIT MCP. Anonymous hosted MCP limits ⚠ unverified | optional P1 |
| OpenSERP | self-host, no key (Go binary/Docker), cloud PAYG | browser-rendered multi-engine JSON | MIT (~1.7k★) + Chromium sidecar | heavy (Chromium); excluded from PoC |

Existing OSS search MCPs (GitHub snapshots Dec 2026): official
tavily-mcp (~2.5k★ MIT), exa-mcp (~5.3k), brave-search-mcp (~1.6k,
v2 removed base64 images explicitly to save context), firecrawl-mcp
(~8.0k, 34 tools; keyless hosted tier exists, limits ⚠). Community:
mcp-searxng (~1.4k, SearXNG + cache/failover/proxy — closest competitor;
its HTML-fallback-around-JSON-disable is a deliberate choice we reject),
duckduckgo-mcp-server (~1.6k Python; documents DDG TLS-fingerprint
blocking plain httpx and resorts to curl_cffi impersonation — fragile,
we do not copy this), ddgs `mcp`, openserp+mcp, mcp-omnisearch
(multi-provider, native formats, no cache/dedup layer).

**Legal framing (not legal advice):** three layers must not be conflated —
software licence (SearXNG AGPL vs MIT wrappers), upstream API terms
(e.g. Mojeek cache restriction), and unauthorized-access/scraping exposure
(jurisdiction-specific, unsettled; “public data” ≠ “authorized”). Our
mitigations reduce but do not eliminate risk: conservative serialized
rate, aggressive caching, honour 202/403/429 with stop, no CAPTCHA
solving, no fingerprint impersonation, no proxy rotation.

## MCP framework & Rust ecosystem

- **rmcp 3.13.0** (official Rust SDK, Apache-2.0 since Jan 2026, MSRV 1.88):
  transports via features (`transport-io`, `transport-streamable-http-server`);
  `#[tool_router]`/`#[tool_handler]` macros, schemars-derived schemas;
  weekly-minor churn → pin exact versions, expect churn. Spec 2026-07-28
  support was described as “beta” at launch while the SDK index lists
  Rust Tier 1 — conflict flagged; we conformance-test via smoke tests,
  not claims. Legacy HTTP+SSE: not present as a server transport in 3.x
  (inferred from feature list ⚠) and deprecated by spec — not built.
  Build feature-minimal and **without default `chrono`** per upstream’s
  own RUSTSEC-2026-0543 note (we did: `default-features=false`).
- **reqwest 0.13.5** (rustls, http2, one shared pooled client) chosen over
  ureq (blocking-only; no HTTP/2 found ⚠) and raw hyper (connector wiring).
- **dom_smoothie 0.20** (MIT, actively maintained, Readability.js port):
  ScrapingHub bench F1 0.865 (P 0.785/R 0.963) vs `rs_trafilatura` 0.970,
  Python trafilatura 0.958, readability.js 0.947 — Trafilatura-family ≥
  Readability-family on precision/F1 upstream; `rust-trafilatura` 2.2.9
  needs Rust 1.98.1 (conflicts with rmcp’s 1.88 floor) and has a tiny
  community (2★). PoC ships dom_smoothie behind our cascade; A/B a
  Trafilatura port on our own corpus in P1. The abandoned `readability`
  crate (unmaintained since 2023) is avoided.
- **Full text:** SQLite FTS5 via rusqlite bundled (WAL; one store for
  cache+index) vs Tantivy 0.27 (BM25, but 0.x churn, ~449K SLoC dep tree,
  binary/compile cost unmeasured ⚠). Japanese: `unicode61` makes unspaced
  clauses single tokens (bad); `trigram` substring tokenisation is the
  PoC choice. Lindera morphological tokenisation is the known fix
  (JQaRA: words-alone nDCG@10 0.4848 vs 0.458 naive-BM25 baseline), but
  embedded UniDic ≈1.3 GB / IPADIC-NEologd ≈700 MB are disqualifying;
  IPADIC embedded size ⚠ unverified — P1 experiment = pre-tokenise at
  index time / external dictionary, gated on measured ja nDCG + size.
- **Cache/compression:** moka 0.12 (TinyLFU, sync; upstream itself warns
  it can be overkill for tiny processes — we use it only as L1 with
  SQLite L2), zstd level 3 for bodies, BLAKE3 for content/cache keys
  (xxh3 not surveyed ⚠).
- Rust vs Go: Go is a credible fallback (official SDK, equal extraction
  F1 in shared bench, ~11 ms/page vs Rust ~6.6 ms — irrelevant next to
  network seconds). Rust’s edges for us: Lindera path for Japanese and
  no-GC RSS ceiling. TS/Python lose on runtime/RSS/distribution for a
  local-first single binary despite SDK popularity. Third-party MCP
  throughput benches (Rust 4,845 RPS vs Go 3,616 vs Node 423 vs Python
  259, old versions, synthetic ⚠) are directional only.

## Ranking, dedup, extraction, token budgets

- **RRF** (Cormack et al. 2009): `1/(k+rank)`, k=60 TREC-tuned default;
  sweep {10,60,100} on our golden set (P1). BM25 defaults k1=1.2, b=0.75
  (Elastic/Wikipedia consensus ranges: k1 0.5–2.0, b 0.3–0.9).
- **MMR** (Carbonell & Goldstein 1998): λ≈0.7 focused / 0.3 exploratory
  starting points; paper evidence is thin (5-user pilot) ⚠ — treat as
  sweep parameters. We apply MMR after dedup over top-30.
- **Near-dedup:** canonical URL → SimHash 64-bit Hamming ≤3 *candidate*
  (Manku et al. 2007, 8B pages) → confirm with Jaccard ≥0.80 before
  dropping. MinHash/LSH reserved for corpus scale (P2).
- **Signals (PoC priors, logged, capped):** authority patterns (docs.*,
  known dev domains), version match ×1.25 / wrong-major ×0.80, language
  match ×1.15 (small cross-language penalty 0.95 — ja queries often
  legitimately want en official docs). Undated docs are never penalised
  for unknown recency.
- **Extraction:** Trafilatura cascade (clean → rules → compare-vs-
  Readability → jusText-lite → JSON-LD rescue) is the behavioural model
  for our cascade; Defuddle (JS, no independent F1 found ⚠) contributes
  code-standardisation ideas only. Benchmarks conflict across corpora
  (Trafilatura self-bench F1 0.926 vs Readability 0.853, 2026-10-02;
  Bevendorff 2023 combined: Trafilatura 0.883, Readability 0.861 best
  median; WCXB 2026: article 0.924/0.871, docs 0.888/0.883, forums ≤0.79).
  **Japanese is unverified for every extractor** (Trafilatura’s own test
  languages exclude ja; Readability scoring is English-comma-biased;
  multilingual-2025 macro: Readability 0.838 > Trafilatura 0.77, Chinese
  hardest) — our golden set must stratify ja separately.
- **Token reduction:** Exa Highlights / Tavily Extract (~800-char chunks,
  1–5/source) / Context7 (tokens+offset paging) are the documented
  shapes; vendor magnitude claims (16×, 95%…) are self-evaluated,
  unreplicated ⚠ — we measure locally (raw HTML → extracted → highlights
  tokens + nDCG on frozen snapshots, failures counted). Structural
  chunking (headings/sections, never split code/tables) beats semantic
  chunking in cited studies (no consistent gain ⚠ secondary summaries).

## Competitors (positioning)

Hosted APIs compete on index quality/semantic ranking/anti-bot
extraction, then meter a free tier: Tavily (1k credits/mo free, $0.008
PAYG), Exa ($10/mo, highlights-first, lean 2-tool MCP template),
Firecrawl (1k free credits; 34-tool surface; crawl warns about token
overflow), Brave ($5/1k, token-budgeted LLM-context endpoint, removed
base64 images to save context), Context7 (versioned library docs;
private backend despite MIT server), Perplexity/You.com (sell answers;
You.com free MCP 100 queries/day). Table stakes we match: lean
search+fetch surface, server `instructions`, token budgets, pinned
installs, Host/Origin guards on HTTP. We do not chase: proprietary
index quality, JS rendering, crawl/map/agent/answers, docs indexes.

## Security (summary; full model in docs/security.md)

Threats: SSRF to private/metadata addresses (incl. encoding tricks —
validate resolved IPs, never string-match), DNS-rebinding TOCTOU
(connect only to validated addresses, keep hostname for SNI/certs;
pinning void through proxies — we disable proxies), redirect-chain
SSRF (mcp-server-fetch GHSA cluster Oct–Nov 2026 proves per-hop
revalidation is where implementations fail), robots.txt as policy-not-
security (if claimed, bypasses become bugs against the documented
boundary), indirect prompt injection (labelling is probabilistic;
enforceable controls are read-only tools + client-side approvals),
cache poisoning (hashed length-prefixed keys, errors uncached),
DoS (decoded-byte caps count post-decompression; total+connect+read
timeouts; gzip-only in PoC), secret leakage (env-only keys, generic
errors), dependency vulns (`cargo audit`, pinned lockfile), supply
chain (no floating `@latest`, SHA256SUMS, CI-built releases), HTTP
rebinding against the daemon itself (Host/Origin/token), privacy
(queries leave the machine unless backend is self-hosted).


## Package registry APIs (verified 2026-12-10, PR-B basis)

Live-verified against official docs/endpoints: npm registry search
(`GET /-/v1/search`, size≤250, no auth, no published UA policy — we send
an identifying UA anyway; 429 backoff); Hex (`GET /api/packages` returns
a top-level array embedding full release histories — cap body, parse
name/html_url/meta.description only; **User-Agent required** (400
without); unauthenticated 100/min/IP, ETag supported); PyPI has **no
public search API** — official JSON API is exact-name lookup only, so
our PyPI backend resolves the first query token as a package name;
pub.dev has **no official search API** (`/api/packages?q=` ignores `q`;
undocumented `/api/search` returns names only, ≤100 results) — deferred
per ADR-0012; OSV (`POST /v1/query`) is exact package(+version,
ecosystem-required-when-named) lookup, not search — ecosystem strings
are case-sensitive canonicals (`PyPI`, `crates.io`, `npm`, `Hex`), so
our backend only fires with an explicit ecosystem hint token and
otherwise returns Empty without a network call; crates.io `per_page`
max 100 (we request ≤50) with a 1 req/sec data-access policy (token
bucket 1/s); GitHub repo search unauthenticated 10/min search bucket +
60/hr primary, User-Agent required.


## Release tooling (verified 2026-12-10/11, PR-D basis)

SBOM options compared: cargo-cyclonedx 0.5.10 (OWASP CycloneDX org,
Apache-2.0, native CycloneDX JSON honoring features/targets, omits
dev-deps — locally verified 313 components at spec 1.5 with
`--all-features` vs 305 without; we ship the all-features variant so
the http binaries' axum stack is inventoried); Syft via
anchore/sbom-action (fast prebuilt binary but third-party JS action
with job token + weaker Rust fidelity — deferred); cargo-about is a
licence tool, not an SBOM generator; hand-rolled Cargo.lock scripts
rejected for this release (cargo-cyclonedx verified working).
Provenance: `actions/attest` v4 (first-party successor to
attest-build-provenance), SHA-pinned, `subject-checksums` over the
SHA256SUMS file; cosign blob signing deferred (duplicates attest's
Sigstore flow). Publishing via `gh` CLI in a single publisher job
(softprops/action-gh-release healthy but a third-party JS action
holding contents:write — deferred). MSRV: dedicated toolchain job
rather than cargo-msrv in CI (verified locally at 1.89 — rusqlite
0.43/uuid 1.29 declare 1.89).

## FTS profiling vs naive scan (2026-12-11, change 005)

Local cache search uses SQLite FTS5 (trigram tokenizer, BM25) inside the
same rusqlite-bundled store as the cache — no Tantivy/second index.
Alternatives considered: Tantivy (standalone BM25 index; rejected for
0.x churn + binary size, see MCP/Rust section above), Meilisearch /
Typesense sidecars (extra service process — violates single-binary),
naive decompress-and-scan (no index maintenance, but O(corpus) per
query with zstd decompression of every page).

Measured locally with `bench --bigdb <MB>`: the runner now prints an
`fts_profile` line comparing FTS5 lookup (median of 5) against a naive
decompress+substring scan of every cached page on the identical corpus
(`cache.all_canonicals()`), with hit counts for both. Numbers are
recorded in docs/benchmark.md per run — upstream/OSS numbers are never
quoted as local results (AGENTS.md rule 5). Revisit Tantivy only if the
naive baseline or FTS5 p50 at 100MB misses the docs/performance.md
targets.

## Search-engine landscape update (2026-12-10, change-005 follow-up research)

Keyless/permitted web backends, verified against primary docs:

| Backend | Endpoint | Auth/limits | Index | Licence/terms caveat |
|---|---|---|---|---|
| Mwmbl v2 | `GET https://api.mwmbl.org/api/v2/search/?q=` | anonymous 1,000 req/mo + 1 req/s per IP; free key 2,000/mo 5 req/s (key transport header-vs-param ⚠ verify) | own volunteer index (+ optional wikipedia/google-suggested sources — avoid combined-search) | code AGPL-3.0; result caching terms ⚠ check developer.mwmbl.org/terms before persistent caching |
| Marginalia v2 | `GET https://api2.marginalia-search.com/search?query=&count=` | test key `public`; free email key (non-commercial); numeric limits ⚠ unpublished | own crawler ("small web" bias), slow freshness | result data CC-BY-NC-SA 4.0 on free keys — legal review needed before redistributing snippets via MCP |
| Mojeek (keyed) | `GET https://api.mojeek.com/search?q=&fmt=json` ⚠ host discrepancy vs docs page | £2/1k Startup 5qps ≤10 results, card for trial; Business £3/1k indefinite storage | own index (>9B pages self-reported ⚠) | Startup cache ≤1h; Business storage rights |
| Brave (keyed, existing) | existing backend | $5/1k, $5/mo credit w/ card | own index, JP via country=JP | transient-storage-only ToS conflicts with persistent cache ⚠ revisit |

Dead ends (verified 2026-12-10): Google Programmable Search closed to new customers (discontinued 2027-01-01; caching/mixing barred); Bing Web Search API retired 2025-08-11; Startpage has no own index (Google+Bing syndication) and no API; Qwant no current official API; DDG Instant Answer API is not web search and html/lite scraping fails our no-evasion constraint (2026 anomaly challenges). YaCy needs a JVM peer (breaks single-binary) — power-user localhost only. Common Crawl CDX answers URL-capture lookups, not keyword queries — usable only as known-URL archive enrichment. Yandex/Baidu keyed+paid (XML-in-base64 / CN account) — not defaults. Japanese quality of every keyless candidate is ⚠ unverified (none claims JP strength).

Adoption order: Mwmbl (anonymous, self-throttled ≤1req/s, supplementary) → Marginalia (only after licence decision on CC-BY-NC-SA) → Mojeek keyed opt-in. Full source list in the research notes of this change (official docs/pricing/ToS pages accessed 2026-12-10).

## Competitor techniques (2026-12-10)

Adoptable patterns (no code copied; Firecrawl AGPL-3.0, Crawl4AI/OpenSERP runtimes incompatible):
query-guided highlights/chunks as content view (Exa contents, Tavily chunks) — our extract already does relevance extraction; FTS5 `bm25(pages_fts, w_title, w_text)` per-column weights (BM25F) — cheapest ranking win, sweep on golden; Context7 version rules (adjacent-to-product = strong pin, bare number weak, migration construction suppresses) + served-version reporting; freshness cues → per-intent max-age/timelimit mapping (Tavily separates time_range from max_age_hours); weighted + index-family-capped RRF with intent-dependent MMR λ (Elastic RRF equal-weight is the baseline; multimodal weighted-RRF transfer ⚠; golden ablation pending — weights are heuristic until measured); rule-based supplementary subquery variants in deep mode, original query always retained, cap 3 (Parallel/GPT-Researcher shape without LLM); sitemap-first site map with path regex + errors-vs-data accounting (Firecrawl pattern); static acronym/operator expansion tables.

Rejected/deferred with reasons: Jina Reader as default (Terms §4.5(iii) competing-service + §4.5(iv) anti-scraping clauses, CC-BY-NC models); SPLADE/ColBERT in-core (needs own corpus/index — incompatible with ≤256MB RSS + remote backends); LLM synthesis/planners (Tavily include_answer, GPTR planner, Parallel Task API); local cross-encoder reranker deferred as opt-in experiment (tract + qint8 MiniLM-L6 23.2MB verified size, Apache-2.0; tract MSRV ≥1.91 ⚠ conflicts our 1.89 floor today — revisit when MSRV rises; fastembed-rs pins ort rc + downloads binaries/models by default).

## Tor transport (2026-12-10)

Verdict: external tor daemon + `socks5h://` (remote DNS) first, fail-closed, off by default; arti-client as gated PoC only (MSRV 1.92 > our 1.89, pre-1.0 API churn, possible `exit(1)` on obsolete consensus, ~40 direct deps); embedded C tor deferred (per-arch bundles + supervision breaks single-binary).
Critical verified semantics: reqwest maps `socks5://`→local DNS (leaks .onion label to local resolver) vs `socks5h://`→proxy DNS — only socks5h acceptable. SSRF IP-pinning and socks5h are mutually exclusive (resolve() overrides bind the local path only); reqwest falls back to DIRECT connections when no proxy intercepts, so Tor mode needs `Proxy::all` + env-proxy scrubbing + pre-validation, never `.no_proxy()`/custom-None.
Onion search: Ahmia has no official API; ToS prohibits scraping without permission and robots disallows /search/ — do NOT ship an automated Ahmia backend by default (user-initiated opt-in queries only, permission-first). Alternatives (OnionLand/Tor66) have comparable or unverified terms.
