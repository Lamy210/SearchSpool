# Benchmarks — method & results

Rules (AGENTS.md #5): identical conditions before/after; failed requests
count as failures (never excluded to inflate speed); speed claims ship
with accuracy/information-retention numbers; machine, build flags and
date recorded; synthetic numbers are labelled synthetic.

## Harness

`searchspool bench` (offline, deterministic, no network):

1. Extraction/token reduction on a fixture page (article + code +
   nav/sidebar/footer boilerplate).
2. Page-cache get latency (L1 after first touch), n=200.
3. Search-cache latency through the engine (seeded entry), n=200.
4. Batch of 30 identical (coalesced/cache) queries.
5. Synthetic golden-set nDCG@10: single-backend ranking vs RRF-fused.
6. FTS5 search over cached pages.

Live checks (manual, dated, recorded here): MCP stdio smoke
(initialize/tools-list/tools-call), Streamable HTTP smoke incl.
evil-Host → 403, live `web_fetch` of example.com, live opt-in DDG
search attempt.

## Results — 2026-12-11, macOS ARM64, release (thin LTO), Rust 1.96.1

```
$ searchspool bench        # 3 consecutive runs, medians/ranges shown
extraction: raw_html_tokens=1866 extracted_tokens=63 query_highlights_tokens=63
  reduction_vs_raw=96.6% (extracted) 96.6% (highlights)
cache_page_get_ms: p50=0.000 p95=0.000 (n=200)        # L1 hits, sub-µs scale
cache_search_ms:   p50=0.003 p95=0.004 (n=200)        # L1, stable across runs
cache_page_cold_l2_ms: p50=0.009 p95=0.012-0.038 (n=50/run, L1 invalidated/read)
batch30_cache_ms=0.1-0.2 ok=30/30 · batch30_distinct_cache_ms=0.1 ok=30/30
ja_extraction: raw=172 extracted=126 highlights=87 retained=true
synthetic_ndcg@10: single_backend=0.436 rrf_fused=0.887 ratio=2.032 (4 synthetic cases: en-docs/ja-docs/github/versioned)
fts_search_ms=0.17-0.24 hits=1
cache_stats: pages=1 searches=31 db_bytes=49152
binary: 11 MB · idle RSS ~10 MB (ps, stdio, no backends) · --version 0.011 s
tests: 56 unit + 19 integration (mock SearXNG/HTTP server) — all pass (superseded 2026-12-10: now 69 unit + 24 integration, both feature sets; see change-005 section)
       cargo audit: clean (313+ deps scanned, 2026-12-10)
       clippy -D warnings clean (both feature sets); cargo fmt clean
tools/list total definitions: 2,866 chars (measured via tools/list)

$ searchspool bench --live-search "tokio async runtime"   # DDG opt-in env
live_search: elapsed_ms=1568.7 FAILED (counted): ddg-unofficial: blocked

$ searchspool fetch https://example.com/                  # live fetch OK
[fresh tokens~116] Source: https://example.com/ … (extracted, delimited)
```

### Live SearXNG E2E (2026-12-11, Docker `searxng/searxng` on this Mac)

Settings lesson: JSON requires `search.formats: [html, json]` — putting
`formats` under `server:` is silently ignored and `/search?format=json`
answers 403 (verified by configuration A/B during this run).

```
cold (fresh cache dir, process spawn included, count=8, fast mode):
  "tokio async runtime"  x3: 264 / 235 / 284 ms, tokens~618-666, real results (docs.rs/tutorial)
  "rust ownership":            291 ms, tokens~859
  "Rustの非同期処理" (lang=ja): 720 ms, tokens~1437 (within the 1,500 default)
warm (same cache, process respawn): 18 ms, cache_hit=true
bench --live-search (deep): 327.7 ms, results=8, tokens~758, trace searxng:ok(16)
```

These are localhost-backend numbers (SearXNG and SearchSpool on one
machine): they verify the E2E path, ranking output quality spot-checks
(top results are the official Tokio docs), and budget enforcement on
real data — they do NOT establish WAN P95. DDG opt-in from this IP
remains blocked (counted failure, 1.57 s to fail-fast).

Golden live run (2026-12-11, same local SearXNG, paced 500 ms/query;
> NOTE (round-2 re-review): this run predates the golden_hit host+path
> fix and the HEAD-resolution fix, so its hit@10 understates the GitHub
> stratum. Treat as superseded pending a re-run on unthrottled egress.
redirect-resolved hits): queries=110 ok=26 errors=84 hit@10(ok)=0.115
version_match=0/0 (versioned docs queries all failed upstream).
Breakdown: packages 15/15 OK (official registry APIs), github 6/10,
docs 5/70, papers 0/15. The 84 failures are upstream engine
suspensions from this egress IP (SearXNG `unresponsive_engines`:
duckduckgo timeout/CAPTCHA, google-cse too-many-requests; brave
engine worked until its own throttle). These numbers therefore do
NOT estimate search quality — they demonstrate (a) the harness works
end-to-end with failures counted, (b) official-API deep results stay
available while web engines are suspended, and (c) representative
rates need unthrottled egress or a Brave API key. First paced run
before engine suspension-config (brave-only general category +
absolutized /go/ links) is not comparable and is not reported.

### Load / BigDB / Task modes (2026-12-11)

```
$ searchspool bench --bigdb 100        # local file DB, no network
bigdb: target_mb=100 pages=794 live_bytes=104955904 cold_get_p50=0.031 cold_get_p95=0.051 fts_hits=5 fts_ms=159.519 (single-shot; L1-cold only — SQLite/OS caches warm, same-page reads)
  (build+measure wall ~10.2s; cold = L1 invalidated per read)

$ searchspool bench --load-agents 30   # live local SearXNG (brave-only config)
load_agents: n=30 ok=0 errors=30 wall_ms=1010 p50=509 p95=908 max=1009
  (distinct cold queries; ALL failed with upstream empty responses —
  the free brave engine throttled this egress IP after the golden run.
  Counted failure, not a SearchSpool latency result.)

$ searchspool bench --task "tokio async runtime"
task: search FAILED (counted): empty response (same throttled window;
sequential single queries succeeded at 235-328 ms earlier the same day
in the PR-B session — see Live section above).
```

Findings: (1) L1-cold reads (SQLite/OS page cache warm, same page) stay ≤0.1 ms at 100 MB live DB locally — true disk-cold remains unmeasured;
(2) 30-way concurrent distinct queries against free web engines are
upstream-bound (throttling/empty results), so agent parallelism must
budget upstream rate limits (our per-backend buckets/gates bound our
side; engine suspensions are outside our control); (3) representative
load/task numbers remain unverified pending unthrottled egress.

Notes & honesty labels:

- The extraction fixture’s boilerplate sits outside `<article>`; real
  pages vary. 96.6% is a fixture result, not a web-wide claim.
- Cache latencies: L1 hits are sub-µs; cold L2 (SQLite+zstd per read,
  L1 invalidated every iteration) p50 0.009 ms — both far under the 20 ms
  target on this machine, but this is a 1-page in-memory/empty-ish DB;
  L1-cold behaviour at 100MB+ scale measured (above); true disk-cold (OS cache eviction) remains unmeasured.
- Synthetic nDCG (4-case synthetic corpus: en/ja/github/versioned) proves the fusion code path improves
  over a single adversarially-ranked list; it is **not** evidence about
  web ranking quality. The 40–60-query pooled golden set with ja/en
  strata, qrels and must-include snippets is roadmap P1
  (see `docs/research.md` §Evaluation).
- Fast-search P95 ≤ 2 s: verified LOCALLY against a Docker SearXNG on the
  same machine (cold 235–291 ms, see Live section above); WAN/Brave/Tavily
  latency remains unverified. The deadline structure (2.5 s/backend, 4 s overall in fast mode)
  bounds worst case above the 2 s target for slow backends — an honest
  tension to resolve in P1 measurement (either the deadlines or the
  target moves, with data).
- Live DDG (opt-in): `SEARCHSPOOL_ALLOW_UNOFFICIAL_SCRAPE=1 search …` →
  `blocked by upstream (likely bot protection)`, trace `ddg-unofficial:blocked`,
  single serialized attempt, no retry storm. As researched, DDG blocks
  datacenter/residential automation unevenly; treat the fallback as
  best-effort.
- Live fetch: `fetch https://example.com/` → 39-token extracted body,
  correct title/delimiters, ~94 output tokens total incl. wrapper.

## Change 005 rerun (2026-12-10, macOS ARM64, release build `0.1.0-alpha.1`)

Conditions: local Docker SearXNG (`searxng/searxng`, brave-only general
category, this egress IP). Circuit-breaker build (Empty-neutral) — see
ADR-0014. All failures counted; nothing excluded.

Golden (110 queries, deep, paced 500 ms, redirect-resolved hits):

```
golden: queries=110 ok=36 errors=74 hit_at10_ok=0.444 hit_at10_all=0.145 version_match=0/10 latency_ms p50=499 p95=6938 backends_ok=[arxiv-api=15,crates-api=15,hex-api=15,npm-api=15,pypi-api=13,openalex-api=11,osv-api=8,github-api=6]
golden_by_category docs:     total=70 ok=0  ok_rate=0.000 hit_at10_all=0.000 version_match=0/10
golden_by_category github:   total=10 ok=6  ok_rate=0.600 hit_at10_ok=0.000 hit_at10_all=0.000
golden_by_category packages: total=15 ok=15 ok_rate=1.000 hit_at10_ok=0.800 hit_at10_all=0.800
golden_by_category papers:   total=15 ok=15 ok_rate=1.000 hit_at10_ok=0.267 hit_at10_all=0.267
```

Reading (honest): the brave engine returned empty responses for every
docs query in this window (upstream throttling already present at run
start — sequential single queries via OpenCode had succeeded ~30 min
earlier), so docs representative rates remain UNVERIFIED; the new
per-category output makes the failure locus visible instead of hiding
it in one aggregate. Official-API routes carried their categories:
papers 15/15 ok (arxiv-api ok on all 15, openalex-api on 11; hit@10 low
because expected-domain sets don't match arXiv abs pages — quality
signal, not availability), packages 15/15 ok hit@10 0.800, github 6/10
ok with 0 hits on those six (recorded as-is).

Load/task (same throttled window):

```
load_agents: n=30 ok=0 errors=30 wall_ms=10006 p50=5004 p95=10005 max=10005 (distinct cold queries, failures counted)
task: query="tokio async runtime" search FAILED (counted): searxng: empty response
```

OpenCode real-connection verification (2026-12-10): daemon (http
feature, `127.0.0.1:8765`, SearXNG env) + temp project
`.opencode/opencode.jsonc` remote MCP (`http://127.0.0.1:8765/mcp`)
+ real OpenCode v2.3.2 (`opencode run`, user HOME auth kept).
Session 1 (sequential): `web_search "tokio async runtime"` executed via
searchspool, top title reported. Sessions 2+3 (concurrent):
`web_search` executed in both, top titles reported. Daemon `/healthz`
afterwards: `searches=3` (0 before), breaker `searxng` closed/0
failures — three OpenCode sessions shared one daemon/engine instance.
Note: the brave engine's `/go/v1/...` redirector URLs surfaced to the
agent (absolutized to the instance base); agents following them still
land via the instance. `stats --addr` showed the same counters under
`daemon_health` (its top-level `breakers` is the stats process's own
engine — empty when idle, by design).

Bigdb/FTS profile (`--bigdb 100`, same conditions; FTS measured before
the naive scan, so the scan benefits from warm OS/SQLite caches):

```
bigdb: target_mb=100 pages=794 live_bytes=104955904 cold_get_p50=0.053 cold_get_p95=0.252 fts_hits=5 fts_ms=274.389
fts_profile: pages=794 fts_p50_ms=274.389 naive_scan_ms=144.879 speedup=0.5x fts_hits=5 naive_hits=794 (naive = decompress+substring scan of every page, unranked)
```

Honest reading: at 794 very-large synthetic pages (~130 KB live each),
decompress+scan beats the FTS5 trigram lookup — FTS advantage scales
with page COUNT, not bytes, and this corpus has few pages. Cold L2 gets
stay ≤0.25ms p95 at 100 MB live. A many-small-pages corpus is the
representative FTS case and remains to be profiled; the harness now
prints both numbers on identical corpus so the comparison is
repeatable. FTS remains the shipped path (ranked BM25 top-5 vs unranked
scan; index cost is paid at insert, not query).

Lane A cache-constraint fix (same change, pre-merge): origin
`Cache-Control` reuse constraints (`must-revalidate`, `Vary: *`,
`private`, `s-maxage`) are now persisted per page row; stale-if-error
hard-excludes must-revalidate/Vary:* rows and private responses are
never stored. Regression coverage: `cache_control_directives_parsed`,
`must_revalidate_persists_across_put_and_update`,
`must_revalidate_and_vary_star_never_serve_stale`,
`cache_control_constraints_persisted_from_origin`. Daemon-lock flake
investigation: 23 consecutive local runs (isolated ×15, full-lib ×8)
passed; kernel flock arbitration verified sound (same-process second
fd blocks); temp dirs uniquified (pid+counter+timestamp) against
pid-reuse/leftover collisions. Totals now 71 unit + 26 integration.

Change 006 planner rerun (2026-12-10, same local SearXNG/brave conditions):

```
golden: queries=110 ok=40 errors=70 stale_served=0 hit_at10_ok=0.400 hit_at10_all=0.145 version_match=0/10 latency_ms p50=499 p95=13383 backends_ok=[crates-api=15,hex-api=15,npm-api=15,openalex-api=15,pypi-api=13,osv-api=8,github-api=6,searxng=5]
golden_by_category docs:     total=70 ok=4  ok_rate=0.057 hit_at10_all=0.000 version_match=0/10
golden_by_category github:   total=10 ok=6  ok_rate=0.600 hit_at10_ok=0.000
golden_by_category packages: total=15 ok=15 ok_rate=1.000 hit_at10_ok=0.800
golden_by_category papers:   total=15 ok=15 ok_rate=1.000 hit_at10_ok=0.267
```

vs change-005 run (ok=36, docs 0/70): ok rose to 40 with docs 4/70 in
the same throttled window (searxng ok=5) — a single-run correlation,
NOT a controlled A/B attribution to the planner (upstream behaviour
varies minute to minute); packages/papers/github unchanged. Cost:
p95 latency rose 6.9s->13.4s, BREACHING the 10s deep overall budget
because subqueries each got a full deadline (review H2, fixed after
this run with one shared wrapper deadline; rerun recorded below).
Docs representative rate remains upstream-bound/unverified. BM25F title
weight verified at fixture level only (title-beats-body unit test);
no corpus claim made.

Post-review-fix rerun (shared wrapper deadline, provenance fixes;
2026-12-10, same throttled window variance):

```
golden: queries=110 ok=36 errors=74 stale_served=0 hit_at10_ok=0.444 hit_at10_all=0.145 version_match=0/10 latency_ms p50=499 p95=12370 backends_ok=[crates-api=15,hex-api=15,npm-api=15,openalex-api=15,pypi-api=13,osv-api=8,github-api=6,arxiv-api=3]
golden_by_category docs:     total=70 ok=0  ok_rate=0.000 hit_at10_all=0.000 version_match=0/10
golden_by_category github:   total=10 ok=6  ok_rate=0.600 hit_at10_ok=0.000
golden_by_category packages: total=15 ok=15 ok_rate=1.000 hit_at10_ok=0.800
golden_by_category papers:   total=15 ok=15 ok_rate=1.000 hit_at10_ok=0.267
```

ok returned to 36 (docs 0/70 this window) — confirming the previous
run's docs=4 was upstream variance, not a planner effect. Latency
p95 12.4s includes per-result redirect resolution in the harness;
the search itself is now bounded by one shared mode deadline.

Change 007 ranking (2026-12-10): offline bench synthetic nDCG@10
0.887 -> 0.915. Attribution: the synthetic fixture uses unknown
sources ("A"/"B"), so weights/diminishing do NOT apply there — the
delta comes from intent MMR lambda alone (Github 0.85, versioned
0.9 vs flat 0.7). Per-hit source weights (1.2-1.3 official boosts,
0.7 local demotion, same-family diminishing) are heuristic constants,
fixture-tested for direction only; no golden ablation exists while
upstream windows throttle docs queries. Do not quote 0.915 as
evidence for the weights.

Change 008 engines live smoke (2026-12-10): Mwmbl anonymous backend
(`SEARCHSPOOL_ENABLE_MWMBL=1`, no SearXNG configured) one-shot CLI
search "tokio async runtime" returned relevant results (tokio.rs at
rank 2) — backend live-verified. Mojeek/Marginalia: no operator keys
in this environment; parse-tested only (⚠ live unverified). Quota
note: anonymous Mwmbl allowance is 1,000 req/month/IP — opt-in only.

Change 009 pkg-docs live smoke (2026-12-10): deep packages search
"serde crates docs" resolved https://docs.rs/serde (plus repository)
from crates.io metadata into the fused results. "tokio crates
documentation" resolved the GitHub repository; its docs.rs link fell
below the top-12 cut in that run (recorded as-is).

Change 011 expanded golden (215q, rev 3357b67 tree, 2026-12-10/11,
same throttled SearXNG window — brave empty throughout):

```
golden: queries=215 ok=80 errors=135 stale_served=0 hit_at10_ok=0.688 hit_at10_all=0.256 official_at10_all=0.256 uniq_domains_mean=3.12 version_match=0/25 latency_ms p50=499 p95=8193 backends_ok=[hex-api=34,npm-api=34,pkg-docs=34,crates-api=31,openalex-api=30,pypi-api=29,arxiv-api=27,osv-api=21,github-api=14,searxng=1]
golden_by_category docs:     total=130 ok=1  ok_rate=0.008 hit_at10_all=0.000 version_match=0/25
golden_by_category github:   total=20  ok=14 ok_rate=0.700 hit_at10_ok=0.143
golden_by_category packages: total=35  ok=35 ok_rate=1.000 hit_at10_ok=0.914
golden_by_category papers:   total=30  ok=30 ok_rate=1.000 hit_at10_ok=0.700
```

Official-API categories carried the set again (pkg-docs ok on 34
package queries). Docs representative rate remains unverified
(upstream-bound). Papers aggregate hit@10 was 0.700 (21/30 across
old+new sets; no subset comparison is claimed — the earlier 0.267
was a different window). Disclosure: this run used the
pre-cherry-pick stacked tree (rev 3357b67 binary), predating the
merged pkg-docs bucketing and Tor cache-check fixes, and its dataset
included 3 packages rows duplicating originals (since replaced in
this change) — read the numbers as that tree/window's record, not
HEAD evidence.

Change 012 live smoke (2026-12-11): deep packages search
"serde 1.0 crates documentation" resolved https://docs.rs/serde/1.0
(version-aware pkg-docs link) into fused results. Chunked FTS
indexing verified at unit level (packing/CJK/cap/dedup); corpus-level
quality delta unmeasured (fixture direction only).

Change 013 FTS tokenizer comparison (`bench --fts-compare`, 600-page
mixed en/ja corpus, identical for all three; trigram is the shipped
chunked index, unicode61 whole-page rows in a temp DB, naive =
decompress+substring scan):

```
fts_compare en-words query="async runtime": trigram_hits=10 trigram_p50_ms=0.611 trigram_p95_ms=1.370 unicode61_hits=10 unicode61_p50_ms=0.133 unicode61_p95_ms=0.244 unicode61_errors=0 naive_hits=30 naive_p50_ms=1.845 naive_p95_ms=2.172
fts_compare ja-substring query="非同期ランタイム": trigram_hits=10 trigram_p50_ms=0.455 trigram_p95_ms=0.685 unicode61_hits=0 unicode61_p50_ms=0.037 unicode61_p95_ms=0.069 unicode61_errors=0 naive_hits=30 naive_p50_ms=1.884 naive_p95_ms=1.910
fts_compare ja-word query="並行処理": trigram_hits=10 trigram_p50_ms=0.217 trigram_p95_ms=0.292 unicode61_hits=0 unicode61_p50_ms=0.036 unicode61_p95_ms=0.055 unicode61_errors=0 naive_hits=30 naive_p50_ms=1.845 naive_p95_ms=2.140
fts_compare build: pages=600 trigram_build_ms=258.2 trigram_db_bytes=2924544 unicode61_build_ms=359.3 unicode61_db_bytes=1392640 (trigram build includes page storage+zstd; unicode61 insert-only; db_bytes are whole-DB file sizes)
```

Findings: unicode61 is faster per query where it works (EN p50=0.133ms
p95=0.244ms vs trigram p50=0.611ms p95=1.370ms), but returns ZERO hits
for unspaced Japanese substring/word queries (whole sentences tokenize
as single tokens) — disqualifying for ja. Trigram matches everywhere
at ~3-5x unicode61 query cost. Naive scan is slowest per query here
(p50~1.85ms p95~2.17ms) and unranked. All unicode61 error counts are 0
(errors surfaced via WARN, none triggered). Caveats: FTS hit counts are
LIMIT-10-capped OR-semantics while naive counts are uncapped
AND-semantics (not comparable as recall); db_bytes compare a
whole-cache DB (pages+zstd+FTS) against a temp FTS-only file; naive
latency here is L1-warm (pages just inserted), understating cold
decompress cost (conservative for the FTS claim). Decision: NO
tokenizer change; trigram (ADR-0003) stands, now measured. Lindera
(dictionary size) and Tantivy (dep churn/MSRV) remain research-only
rejects, unmeasured ⚠.

Reliability/records run (2026-12-11, release http build on main+PR20 tree):

```
load_agents: n=30 ok=6 errors=24 wall_ms=10004 p50=9758 p95=10003 max=10003 (distinct cold queries, failures counted)
soak: secs=120 ops=34261 errors=0 pages=501 searches=31 live_bytes=471040
SBOM (local, cargo-cyclonedx 0.5.10 --all-features): 313 components, spec 1.5
Binary smoke: --version 0.1.0-alpha.1; stdio initialize+tools/list OK;
  serve-http /healthz ok + /mcp initialize OK (version 0.1.0-alpha.1)
```

Load 6/30: the brave engine was in its throttled/empty state for most
of the window (24 upstream-empty failures counted, wall = deep
deadline). Partial success (6) shows graceful degradation rather than
hangs. Soak: 120s offline loop, 34,261 ops, 0 errors — a bounded
smoke, NOT the 24h soak (still not run; formal gate).

Competitor baseline (same window, first 5 per category = 20 queries,
hit@10 vs golden expectations): raw SearXNG JSON API (single call,
brave engine) 0/20 hits vs SearchSpool deep CLI 13/20 (docs 4/5,
packages 5/5, papers 3/5, github 1/5). Interpretation: in a window
where the shared brave engine is empty, SearchSpool's official-API
routes + planner variants carry the set; when brave is healthy the
gap would narrow (earlier windows: searxng ok on sequential singles).
Single-window, single-egress measurement — not a general ranking
claim. Tavily/Exa/etc. MCP comparisons require paid keys (unavailable
⚠) and were not run.

## Before/after protocol (for future changes)

1. Record `git rev`, build flags, machine, backend, date.
2. Run bench + integration tests on both revisions (same machine).
3. Report: p50/p95, error/failure counts (included), tokens in/out,
   nDCG@10 or snippet-recall where ranking/extraction changed.
4. Paste only the summary table into the PR; full logs stay out of git.
