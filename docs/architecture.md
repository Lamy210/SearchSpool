# Architecture

Japanese design notes are acceptable alongside this file; normative specs
live in `openspec/specs/`.

## Overview

```
MCP client (OpenCode / Claude Code / Cursor / ...)
   │  stdio (default)            Streamable HTTP (--features http, loopback+guards)
   ▼
rmcp server ── 4 tools: web_search / batch_search / web_fetch / cache_stats
   │
   ▼
Engine (src/engine.rs)
   ├─ L1 cache (Moka, weighed) ─ fallback ─▶ L2 cache (SQLite WAL: searches + pages + pages_fts)
   ├─ SingleFlight coalescing (identical queries across parallel agents;
   │   leader holds a search slot, followers are promoted if leader dies)
   ├─ Gates: engine search sem(16) · per-backend sem(4, serialized=1) ·
   │   fetch sem(8) — bounded queues = backpressure, never unbounded pile-up
   ├─ Fan-out:  fast = sequential fallback + early stop
   │            deep = parallel FuturesUnordered + deadline
   │   backends (src/backend/): SearXNG (user instance) │ Brave/Tavily (optional keys)
   │                            │ DDG unofficial (opt-in, serialized gate, 1.2s min interval)
   ├─ Ranking (src/rank.rs): RRF(k=60) → signals → SimHash+Jaccard dedup → MMR(λ=0.7) → domain cap
   │                         └─ local FTS list (cached pages) joins fusion
   └─ Fetcher (src/fetch.rs): SSRF guards → pinned DNS → pooled clients
        keyed by (host, validated addr) → manual redirects → robots policy
        (one threaded deadline across DNS/robots/hops/body)
        └─ Extraction (src/extract.rs) in spawn_blocking:
             Readability candidate ⇄ semantic <article>/<main> candidate (cascade)
             → JSON-LD rescue → markdown-ish text (code/tables/headings kept)
        └─ Relevance selection under token budget ([...] joins, offset paging)
```

Key invariants:

- **Stdout purity (stdio):** logs → stderr only (`main.rs` tracing layer).
- **Attribution:** every hit keeps `source`; fused hits merge sources
  (`searxng+brave`) instead of silently blending.
- **Budget enforcement is structural:** search output is re-rendered in a
  shrink loop until the (conservative) token estimate fits; fetch selects
  whole blocks under budget. Oversize single blocks (giant code/table/prose)
  are truncated to budget with fence closure preserved; selection is at
  block boundaries otherwise.
- **Errors never cached**; cache keys are BLAKE3 over length-prefixed
  canonical components (no delimiter collisions).
- **Host-side config ≠ tool args:** `allow_private_addrs`, backend keys and
  the HTTP token are env/CLI only. A tool caller (the model) cannot flip them.

## Modules

| File | Responsibility |
| --- | --- |
| `src/mcp.rs` | rmcp tools, params, server instructions, tool-vs-protocol errors |
| `src/engine.rs` | orchestration: cache → singleflight → fan-out → rank → shape; fetch orchestration |
| `src/backend/` | `SearchBackend` trait + typed `BackendError`; searxng/brave/tavily/ddg impls |
| `src/rank.rs` | RRF, authority/version/language signals, SimHash, Jaccard, MMR, domain cap |
| `src/cache.rs` | SQLite WAL schema, zstd page/search store, FTS5 trigram, L1 Moka wiring |
| `src/fetch.rs` | SSRF-safe fetcher, robots cache/policy |
| `src/extract.rs` | dom_smoothie cascade, HTML→text, token estimator, relevance selection |
| `src/singleflight.rs` | leader/follower coalescing cell |
| `src/bench.rs` | offline deterministic bench (same-condition before/after) |
| `src/config.rs` | env config + safe defaults |

## Cache schema (SQLite, one file `~/.cache/searchspool/searchspool.db`)

- `pages(canonical PK, url, title, text_zstd, raw_hash(BLAKE3), fetched_at, expires_at, etag, last_modified, provider)`
- `aliases(requested PK, final, updated_at)` — redirector→final-page resolution
- `searches(query_key PK, results_zstd, created_at, expires_at)` — query_key =
  BLAKE3(normalised query, lang, category, count, mode, backend_fingerprint, doc_version)
- `pages_fts(canonical UNINDEXED, title, text)` FTS5 `tokenize='trigram'`
  (chosen over unicode61 for Japanese substring recall; Lindera pre-tokenisation
  is a measured P1 experiment — see ADR-0003)

L1: weighed Moka sync caches (searches ~16 MiB, pages ~64 MiB by KiB weight; values carry DB expiry so L1 never outlives its row).
Re-putting a page whose BLAKE3 raw hash is unchanged only refreshes expiry.

## Transports & the “spool”

- **stdio (default):** one process per MCP client. Cache is per-process on
  disk (WAL allows concurrent processes; singleflight coalesces *within* a
  process; identical queries across processes still hit the shared L2 cache).
- **Streamable HTTP (`--features http`):** one shared daemon process —
  this is the spool for 30 parallel agents: one cache, one singleflight
  domain, many MCP sessions. Bind loopback by default; Host/Origin
  allowlist middleware; bearer token mandatory off-loopback
  (`SEARCHSPOOL_HTTP_TOKEN`). Legacy HTTP+SSE is not implemented
  (deprecated by spec, absent in rmcp 3.x).
- **Unix-socket daemon:** P1 candidate (same spool semantics, no TCP
  surface). Not in PoC.

## Config (env)

| Var | Default | Meaning |
|---|---|---|
| `SEARCHSPOOL_SEARXNG_URL` | — | comma list of your SearXNG bases |
| `SEARCHSPOOL_BRAVE_API_KEY` / `BRAVE_SEARCH_API_KEY` | — | Brave optional key |
| `SEARCHSPOOL_ALLOW_UNOFFICIAL_SCRAPE` | off | enable DDG HTML fallback (serialized; may be blocked) |
| `SEARCHSPOOL_CACHE_DIR` | `~/.cache/searchspool` | cache dir |
| `SEARCHSPOOL_SEARCH_TTL_SECS` | 3600 | search cache TTL |
| `SEARCHSPOOL_PAGE_TTL_SECS` | 604800 | page cache TTL |
| `SEARCHSPOOL_RESPECT_ROBOTS` | on | robots.txt policy (success-only enforcement in PoC) |
| `SEARCHSPOOL_ALLOW_PRIVATE_ADDRS` | off | dev/test only |
| `SEARCHSPOOL_HTTP_TOKEN` | — | required for non-loopback HTTP binds |
| `SEARCHSPOOL_HTTP_ALLOWED_HOSTS` | bind-derived | extra Host allowlist entries |

## Concurrency & backpressure

Batch search: ≤32 queries/call, semaphore 8. Fetch: semaphore 8 +
per-request total/connect timeouts + 2 MB decoded cap. DDG backend:
semaphore 1 + ≥1.2 s between starts, stops on Blocked/RateLimited.
Extraction runs in `spawn_blocking` so CPU work never stalls the reactor.
SQLite access is mutex-serialised (short transactions; WAL readers still
concurrent at the file level).

## Failure model

All-backend failure → one tool-level error naming each backend's *kind*
(no upstream bodies). Timeout per backend → fail over (fast) / collect
survivors (deep). Tool-level failures use `CallToolResult::error`
(agent-visible); malformed params use protocol errors. Singleflight
followers share the leader's error rather than stampeding upstream.
