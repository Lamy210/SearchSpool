# SearchSpool

[日本語版](README.ja.md)

Fast, lightweight, local-first Web search/fetch **MCP server** in Rust — one
static binary, no Node/Python runtime, no mandatory paid API.

SearchSpool is built for coding agents: it returns compact, token-budgeted
search results and query-relevant page sections instead of raw HTML dumps,
coalesces identical requests from parallel agents, and caches searches/pages
locally (SQLite WAL + FTS5, zstd-compressed).

- Tools: `web_search`, `batch_search`, `web_fetch`, `cache_stats`
  (tool definitions total ~2.9k chars — deliberately lean)
- Backends (pluggable, attribution preserved):
  your own **SearXNG** instance → **Brave** / **Tavily** / **Mojeek** /
  **Marginalia** Search APIs (optional keys) → **Mwmbl** keyless (opt-in,
  quota-capped) → experimental unofficial DuckDuckGo HTML fallback (**opt-in only**, see below)
- Ranking: Reciprocal Rank Fusion + authority/version/language signals +
  SimHash/Jaccard near-dedup + MMR diversification; query router infers
  docs/GitHub/papers/packages intent, `doc_version` pins versioned docs
- Concurrency: engine/backend/fetch gates with bounded queues, adaptive
  backend ordering (learned latency/success), early termination, strict
  threaded deadlines (DNS→robots→HTTP→parse→DB)
- Extraction: Readability-style cascade (dom_smoothie + semantic-article
  candidate + JSON-LD rescue), code/tables preserved, token-budgeted relevance
  selection with paging
- Safety: SSRF guards (validated-IP pinning, per-hop redirect revalidation),
  robots.txt policy, prompt-injection labelling, read-only tools, no telemetry
- Transports: stdio (default), Streamable HTTP (`--features http`, loopback +
  Host/Origin/token guards; non-loopback binds require a TLS-terminating
  reverse proxy — the bearer token is not protected over plain HTTP).
  Shared-daemon spooling is on the roadmap.

Measured on macOS ARM64 (release build, see `docs/benchmark.md`):
11 MB binary · ~10 MB idle RSS · cache search p95 ≈ 0.004 ms (L1) /
cold-L2 p95 ≤ 0.04 ms · extraction ≈ 97% fewer tokens than raw HTML
(fixture) · 30-query batches (identical & distinct) ~0.1 ms local.
Live search speed depends on your backend (DDG fallback measured blocked).

## Build

```sh
cargo build --release            # stdio MCP server (default)
cargo build --release --features http   # + Streamable HTTP daemon mode
cp target/release/searchspool ~/.local/bin/
```

Requires Rust ≥ 1.89 (MSRV set by rusqlite/uuid; rmcp needs ≥1.88) (pinned deps: rmcp 3.13, reqwest 0.13 rustls).

## Configure a backend (pick one — or several)

There is **no** backend that is simultaneously free, keyless, reliable and
contractually clean (see `docs/research.md`). SearchSpool therefore never
pretends one exists:

1. **SearXNG (recommended for local-first).** Run your own instance with JSON
   format enabled — in current SearXNG that is `search.formats: [html, json]`
   in `settings.yml` (note: `server.formats` is ignored and yields HTTP 403
   on `format=json`; verified live 2026-12-11), then:

   ```sh
   SEARCHSPOOL_SEARXNG_URL=http://127.0.0.1:8888
   ```

   Queries go to *your* instance and onward to its engines — nothing is sent
   to a SearchSpool-operated service (there is none).

2. **Brave Search API (optional key).** $5/1k requests with $5 free credit/mo
   at time of writing:

   ```sh
   SEARCHSPOOL_BRAVE_API_KEY=...
   ```

   **Tavily** (optional; 1,000 free credits/mo at time of writing):

   ```sh
   SEARCHSPOOL_TAVILY_API_KEY=...
   ```

   Tavily wire format is implemented from API docs but not yet verified
   against a live key — treat as experimental until your first call.

   **Mojeek** / **Marginalia** (optional own keys; independent indexes):

   ```sh
   SEARCHSPOOL_MOJEEK_API_KEY=...
   SEARCHSPOOL_MARGINALIA_API_KEY=...
   ```

   **Mwmbl** (keyless, opt-in; anonymous allowance 1,000 req/month/IP):

   ```sh
   SEARCHSPOOL_ENABLE_MWMBL=1
   ```

3. **Unofficial DuckDuckGo HTML fallback (experimental, off by default).**
   Scraping DDG's HTML endpoints is ToS-grey and frequently blocked
   (measured blocked from a residential IP on 2026-12-10). It is strictly
   serialized, stops on block, and never impersonates a browser:

   ```sh
   SEARCHSPOOL_ALLOW_UNOFFICIAL_SCRAPE=1
   ```

Deep `packages` searches also query official registries directly
(crates.io, npm, Hex, PyPI exact lookup, OSV vulnerability lookup when
an ecosystem is named) — no key required for those. (pub.dev has no
official search API and is intentionally not scraped.)

With no backend configured, tools return a clear setup error instead of
silent empty results.

**Tor (opt-in, off by default).** If you run a local tor daemon, fetches
can go through it (fail-closed, segregated cache — ADR-0015):

```sh
SEARCHSPOOL_TOR_SOCKS5H=socks5h://127.0.0.1:9050
```

Only `socks5h://` loopback addresses are accepted (`socks5://` would leak
DNS locally and is refused). When unset, behaviour is unchanged. Scope: Tor governs fetcher fetches (web_fetch, robots, docs
discovery); search-backend API calls stay direct. Onion
access is user-initiated `web_fetch` of specific URLs; there is no
automated onion crawling/search backend (onion search services'
terms prohibit scraping without permission).

Optional worker settings: `SEARCHSPOOL_CACHE_DIR`, `SEARCHSPOOL_SEARCH_TTL_SECS`
(default 3600), `SEARCHSPOOL_PAGE_TTL_SECS` (default 7 days),
`SEARCHSPOOL_RESPECT_ROBOTS=0` (disable robots.txt policy),
`SEARCHSPOOL_ALLOW_PRIVATE_ADDRS=1` (dev only: allow loopback/private fetch
targets — host-side config only, never a tool argument).

## Use with MCP clients

OpenCode (v2 config format):

```jsonc
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "servers": {
      "searchspool": {
        "type": "local",
        "command": ["searchspool"],
        "environment": {
          "SEARCHSPOOL_SEARXNG_URL": "http://127.0.0.1:8888"
        }
      }
    }
  }
}
```

Claude Code / Cursor (generic `mcpServers` format):

```json
{
  "mcpServers": {
    "searchspool": {
      "command": "searchspool",
      "env": { "SEARCHSPOOL_SEARXNG_URL": "http://127.0.0.1:8888" }
    }
  }
}
```

Or register with OpenCode's CLI (writes the same config):

```sh
opencode mcp add searchspool --env SEARCHSPOOL_SEARXNG_URL=http://127.0.0.1:8888 -- searchspool
opencode mcp list   # verify: searchspool connected
```

Verified tool-name mapping, latency/token measurements, failure behaviour and
the fallback policy are in [`docs/mcp-integration.md`](docs/mcp-integration.md).

## CLI (no MCP client needed)

```sh
searchspool search tokio async runtime --count 5 --mode deep --doc-version 1.75
searchspool fetch https://example.com/ --query example --max-tokens 800
searchspool cache-stats
searchspool bench        # offline harness: cache (warm/cold), 30-agent batches, ja fixture, synthetic nDCG
searchspool bench --live-search "tokio async"   # + one live timed search (failures counted)
searchspool serve-http --addr 127.0.0.1:8765   # --features http builds only
```

## Shared daemon (optional)

For many parallel agents, run one daemon instead of per-client stdio
processes (single cache, singleflight domain — see ADR-0011):

```sh
cargo build --release --features http
searchspool daemon start --addr 127.0.0.1:8765   # detached, singleton-locked
searchspool daemon status
curl localhost:8765/healthz                      # counts-only health
searchspool daemon stop
searchspool service install --target launchd     # or --target systemd; --load to enable now
```

Point clients at `http://127.0.0.1:8765/mcp` (remote MCP URL). The
daemon is single-user trust-boundary: loopback by default; non-loopback
binds require `SEARCHSPOOL_HTTP_TOKEN` plus a TLS-terminating proxy.

## Doctor, setup, stats

```sh
searchspool doctor    # backend/cache/daemon/reachability checks (exit 1 on FAIL)
searchspool setup     # print OpenCode + Claude config snippets (env refs only)
searchspool stats     # JSON metrics: cache/flight/backend/pool/RSS/tokens (no queries/secrets)
```

## Tools

| Tool | Purpose |
| --- | --- |
| `web_search` | Search the web. ≤1,500-token default output; category auto-inferred when omitted, `doc_version` pins versioned docs, `fast` adaptive sequential; `balanced`/`deep`/`research` planner tiers (rule-based subquery expansion within one shared deadline) with parallel fusion and early exit; local FTS fallback when all web backends fail. |
| `batch_search` | 1–32 queries in parallel (results in query order; ~12k-token total cap); identical queries coalesce to one upstream call. |
| `web_fetch` | Fetch a URL as clean text; with `query`, returns the most relevant sections within `token_budget`, paged via `offset`. Content is wrapped as untrusted data. |
| `cache_stats` | Local cache/backend diagnostics. |

## Safety defaults

Telemetry off · SSRF guards on (private/loopback/link-local/metadata/CGNAT/
documentation addresses refused, DNS answers pinned, redirects revalidated,
https→http downgrade refused) · 2 MB decoded-body cap · connect/read/total
timeouts · no cookies/auth forwarded on fetch · errors never echo upstream
bodies or secrets · fetched content labelled untrusted with a per-response
random delimiter. Details and honest residual risks: `docs/security.md`,
`SECURITY.md`.

## Status

Pre-1.0 (v0.1.0-alpha.1 prep). 146 automated tests pass; offline bench and MCP
stdio/HTTP smoke tests measured (see `docs/benchmark.md`). Not yet measured:
live fast-search P95 against a real SearXNG instance, 24 h soak, golden-set
web nDCG (roadmap P1).

License: MIT OR Apache-2.0.
