# Requirements

Status: PoC v0.1.0 implements R1–R14 except where marked P1/P2.
Verification: automated tests (`cargo test`), offline bench
(`searchspool bench`), MCP stdio/HTTP smoke tests. See
`docs/benchmark.md` for method and measured values; unverified items are
labelled as such — never as passed.

## Functional

| ID | Requirement | PoC |
|---|---|---|
| R1 | Web search returns ranked, deduplicated results with title/snippet/URL/source attribution | ✅ `web_search` |
| R2 | Batch search: many queries concurrently, identical queries coalesced | ✅ `batch_search` (≤32), singleflight |
| R3 | Fetch a URL to clean text (headings/code/tables/lists preserved) | ✅ `web_fetch` |
| R4 | Query-conditioned section return within a token budget; paging for long pages | ✅ relevance selection + `offset` |
| R5 | Category-aware ranking: general/docs/GitHub/papers/packages | ✅ category boosts (docs/github/papers/packages domains) |
| R6 | Version-aware ranking (query pins a version → matching docs boosted, other-major penalised) | ✅ |
| R7 | ja/en (and CJK) handling: queries, CJK bigram tokenisation, trigram FTS, language-match signal | ✅ basic; golden-set ja stratum is P1 |
| R8 | Multi-backend fusion with per-backend attribution retained | ✅ RRF in `deep`; sequential fallback in `fast` |
| R9 | Local full-text search over previously fetched pages, fused as an extra list | ✅ FTS5 trigram list |
| R10 | Shared daemon spooling many agents onto one cache/one upstream call (Streamable HTTP) | 🟡 HTTP transport shipped behind `--features http` with Host/Origin/token guards; cross-process “spool” semantics = one daemon instance (P1 hardening/metrics) |
| R11 | CLI for humans: one-shot search/fetch/bench/cache-stats/prune | ✅ |
| R12 | Config via env only (no config file needed); secrets only from env | ✅ |

## Non-functional

| ID | Requirement | Target | PoC status |
|---|---|---|---|
| N1 | Idle RSS | ≤ 80 MB | ✅ measured ~10 MB (macOS ARM64 stdio) |
| N2 | Working RSS | ≤ 256 MB | 🟡 body cap 2 MB/page + bounded caches; not soak-measured |
| N3 | Cache-hit search P95 | ≤ 20 ms | ✅ measured < 0.01 ms (L1) on bench |
| N4 | Fast search P95 | ≤ 2 s | ⚠️ unverified live (no real SearXNG measured; mock only) |
| N5 | Default search output | ≤ 1,500 tokens | ✅ enforced by `format_results` budget loop (estimator conservative) |
| N6 | Token reduction vs raw HTML | ≥ 50% | ✅ 96.6% on bench fixture (extracted), fixture-specific |
| N7 | nDCG@10 vs baseline | ≥ 95% | 🟡 synthetic corpus ratio 1.17 (not web evidence); real golden set = P1 |
| N8 | Parallel agents | 30 | ✅ batch of 30 all-cache queries OK in bench; upstream coalescing unit+integration tested |
| N9 | 24 h continuous operation | pass | ⚠️ not run yet (P1 soak) |
| N10 | Mandatory paid API cost | ¥0 | ✅ no backend required to run; DDG opt-in exists but is off by default |
| N11 | Tool-definition token tax | minimal | ✅ 4 tools, ~2.5k chars total definitions (measured via tools/list) |
| N12 | Timeouts/cancellation/backpressure | bounded everywhere | ✅ per-backend + total deadlines, fetch semaphore (8), body caps |

## Security requirements (see docs/security.md for the full model)

S1 SSRF: scheme allowlist, credentials-in-URL refused, resolve-all +
refuse-if-any-non-public, IP-literal validation, DNS pinning via
`resolve()`, per-hop redirect revalidation, https→http downgrade refused,
no proxy. S2 robots.txt enforced when successfully fetched (documented
PoC deviation: fail-open on fetch failure). S3 Prompt-injection labelling:
random per-response delimiters, read-only tools, server instructions.
S4 No secrets in logs/errors; upstream bodies never echoed. S5 Cache keys
are BLAKE3 over length-prefixed canonical components; errors never cached.
S6 HTTP transport: loopback default, Host/Origin allowlist, bearer token
mandatory for non-loopback binds. S7 Telemetry off, no cookies/auth on fetch.

## Explicit non-requirements

JS rendering · CAPTCHA solving · browser impersonation · crawl/map/answers ·
legacy SSE transport · accounts/billing · default-on scraping of any
third-party search page.
