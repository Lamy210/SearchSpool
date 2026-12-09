# Proposal: SearchSpool

## Problem

Coding agents need web search + page fetch, but existing MCP servers are
mostly thin wrappers around a vendor API:

- They require an account/API key and meter every call (Tavily, Exa, Brave,
  Firecrawl) — cost and a third party seeing every query.
- They dump unbounded raw content into context (Firecrawl's own docs warn
  crawl output may exceed token limits; community forks of tavily-mcp exist
  specifically to stop agents over-requesting).
- They ship many overlapping tools (Firecrawl exposes 34), inflating the
  per-request tool-definition token tax and tool-choice errors.
- Community no-key servers add caching/rate-limiting/SSRF guards piecemeal
  in Python/Node runtimes with floating `@latest` installs.

Meanwhile agents run *many parallel subagents* that repeat identical
searches, fetch the same pages, and blow context windows with boilerplate.

## Proposal

SearchSpool: a single-binary Rust MCP server that is a **search spooler**,
not another wrapper:

1. **Pluggable backends, honest defaults.** User-operated SearXNG first,
   then optional keyed APIs (Brave in PoC; Tavily/Exa/Mojeek are trait-ready
   for P1), then an explicitly-labelled unofficial, serialized, opt-in
   DuckDuckGo HTML fallback. No bundled public instance, no fake "free
   unlimited" claims. Per-backend attribution is preserved through fusion.
2. **Aggregation layer.** Cache (L1 Moka + L2 SQLite WAL, zstd bodies),
   singleflight coalescing across parallel agents, batch search,
   sequential-fast / parallel-deep fan-out with early termination.
3. **Ranking layer.** RRF fusion of backend lists (+ local FTS list),
   canonical-URL dedup, SimHash→Jaccard near-dedup, MMR diversification,
   capped explainable signals (authority domain, version match, language).
4. **Extraction layer.** Readability-style cascade producing token-cheap
   text, then query-conditioned block selection under a hard token budget —
   code blocks, tables, headings, version strings and source URLs preserved.
5. **Safety layer.** SSRF-hardened fetching (validated-IP pinning, per-hop
   redirect revalidation), robots.txt policy, untrusted-content labelling
   with random delimiters, read-only tools, no telemetry, generic errors.

## Non-goals (PoC)

- No proprietary index, semantic/LLM ranking, or JS rendering/headless
  browser (pages that need JS fail explicitly with `needs_render`-style
  errors instead of returning boilerplate).
- No crawl/map/answers/research tools (Firecrawl/Perplexity territory).
- No versioned-docs index (Context7's niche; we only *boost* version
  matches in open-web results).
- No CAPTCHA solving, TLS-fingerprint impersonation, or proxy rotation —
  ever. These escalate both ban risk and legal exposure.
- No legacy HTTP+SSE transport (deprecated by the MCP spec, absent in rmcp 3.x).

## Wedge vs incumbents

| Axis | Vendor MCPs | Community no-key MCPs | SearchSpool |
| --- | --- | --- | --- |
| Marginal cost | per-call credits | ¥0 | ¥0 (self-hosted backend) |
| Runtime | cloud / npx | Python/Node | one pinned Rust binary |
| Output size | often unbounded | varies | hard token budgets (default 1,500 search / 3,000 fetch) |
| Parallel agents | each pays | partial caching | singleflight + L1/L2 cache + batch |
| Tool count | 4–34 | 2–5 | 4 lean tools, server instructions carry guidance |

## Success criteria (measured, see docs/performance.md)

Idle RSS ≤ 80 MB · working RSS ≤ 256 MB · cache-hit search P95 ≤ 20 ms ·
fast search P95 ≤ 2 s (backend-dependent, to be verified against a real
SearXNG) · default search output ≤ 1,500 tokens · ≥ 50% token reduction vs
raw-fetch baseline at ≥ 95% baseline nDCG@10 · 30 parallel agents · 24 h
soak · ¥0 mandatory API cost.
