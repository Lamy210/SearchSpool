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
tests: 56 unit + 19 integration (mock SearXNG/HTTP server) — all pass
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

## Before/after protocol (for future changes)

1. Record `git rev`, build flags, machine, backend, date.
2. Run bench + integration tests on both revisions (same machine).
3. Report: p50/p95, error/failure counts (included), tokens in/out,
   nDCG@10 or snippet-recall where ranking/extraction changed.
4. Paste only the summary table into the PR; full logs stay out of git.
