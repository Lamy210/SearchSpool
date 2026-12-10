# MCP client integration — verified 2026-12-11

SearchSpool already ships an MCP server (`src/mcp.rs`, rmcp 3.13); this note
records how to point clients at it and what was measured locally on the
`feat/mcp-server` worktree (`origin/main` `3f2304d`). No new server code was
needed.

## Start

```sh
cargo build --release                 # stdio (default when no subcommand)
target/release/searchspool            # serve MCP over stdio, logs on stderr

# shared daemon (many agents, one cache/engine)
cargo build --release --features http
searchspool daemon start --addr 127.0.0.1:8765
# clients use http://127.0.0.1:8765/mcp
```

The server speaks MCP revision `2025-06-18` and reports
`serverInfo.name=searchspool`. Backends are host-side env only.

## Tool surface

The implementation names are deliberately web-specific. A generic client
request for `search`/`fetch`/`status` maps as follows:

| Generic | SearchSpool | Arguments |
| --- | --- | --- |
| `search` | `web_search` | `query`, `count`, `category`, `language`, `mode`, `token_budget`, `doc_version` |
| `fetch` | `web_fetch` | `url`, `query` (focus), `token_budget`, `offset` |
| `status` | `cache_stats` | none |
| n/a | `batch_search` | `queries` (≤32), plus search fields |

`category` accepts `general|docs|github|papers|packages`. There is **no
explicit `freshness` argument**: freshness is inferred from query cues
(`latest`, `news`, `最新`…), which suppress stale-if-error serving and, in the
planner tiers, add recent subqueries. An explicit time-range parameter is not
forwarded to SearXNG/Brave.

## OpenCode config

```jsonc
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "servers": {
      "searchspool": {
        "type": "local",
        "command": ["/absolute/path/to/searchspool"],
        "environment": {
          "SEARCHSPOOL_SEARXNG_URL": "{env:SEARCHSPOOL_SEARXNG_URL}"
        },
        "protocol": "legacy" // server speaks 2025-06-18; skip the 2026-07-28 probe
      }
    }
  }
}
```

`protocol: "legacy"` is optional but avoids a short-lived probe process.
`searchspool setup` prints the same snippet; `opencode mcp add searchspool --
searchspool` registers it too. Keep any existing general search MCP configured
and use SearchSpool for `web_search`/`web_fetch` first; disable the old server
only after `opencode mcp list` shows `searchspool connected` and a real search
succeeds. This preserves a fallback if a backend is down.

## Measurements (macOS ARM64, release, loopback SearXNG fixture)

MCP stdio client: `initialize` → `notifications/initialized` → `tools/list` →
`tools/call web_search` → `tools/call web_fetch` → `cache_stats`.

| Step | Result |
| --- | --- |
| cold spawn + initialize | 663 ms (first run; warm runs 10–33 ms) |
| `tools/list` | 0.3–1.4 ms, 2,718 chars of definitions (~680 tokens conservative) |
| search (cold/warm cache) | 1.4–6.2 ms / 0.2–0.6 ms; ~104 engine-estimated tokens per call |
| fetch (cold/warm cache) | 1.3–4.3 ms / 0.1–0.3 ms; ~149 output tokens (budget 500) |

Failure behaviour (same harness):

- Backend HTTP 500 → tool result `isError=true` in ~1.2 ms, message names
  `transport_error`; no upstream body or secret is echoed.
- Backend hang → fails at the 2.5 s per-backend deadline (`timeout`), well
  inside the 4 s fast-mode overall deadline.
- No backend configured → `isError=true` setup error in ~0.3 ms naming the
  env vars; never an empty success.
- Expired cached result + backend 500 → stale copy served in ~0.9 ms with a
  `[stale-if-error: …]` marker.
- Empty query → JSON-RPC `-32602`, not a tool error.
- With several backends, fast mode tries them in adaptive order (first
  sufficient list wins); deep mode fuses all successes. A single failed
  backend does not silently produce an empty result.

## Constraints / [UNKNOWN]

- Token counts are SearchSpool's conservative estimator, not a tokenizer.
- This run used a loopback fixture, so it measures protocol/engine overhead,
  not WAN search latency. [UNKNOWN] live SearXNG/Brave latency from this
  revision.
- MCP OpenCode end-to-end was not re-run here; a real OpenCode v2.3.2 daemon
  connection was recorded earlier in `docs/benchmark.md`. [UNKNOWN] whether
  the latest OpenCode build negotiates the 2026-07-28 revision with rmcp
  3.13 (set `legacy` to avoid the question).
- stdio gives each client its own process/cache; use the HTTP daemon for a
  shared cache and singleflight domain.
