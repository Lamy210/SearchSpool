# ADR-0002: Backend chain — SearXNG → Brave → opt-in DDG; no bundled defaults

Status: accepted. Date: 2026-12-10.

## Context

Research (`docs/research.md`) found no backend that is simultaneously
no-key, no-Docker, contractually clean and reliable. DuckDuckGo HTML
scraping is ToS-grey, frequently blocked (verified live 2026-12-10), and
community implementations escalate risk via TLS-fingerprint
impersonation (curl_cffi Chrome) — explicitly rejected here.

## Decision

Pluggable `SearchBackend` trait with typed errors
(RateLimited/Blocked/DisabledFormat/Auth/Timeout/Parse/Transport/Empty)
and preserved source attribution. Chain order:

1. SearXNG instances from `SEARCHSPOOL_SEARXNG_URL` (user-operated, JSON on). Never guess public instances; 403 → `DisabledFormat` with a corrective message.
2. Brave (optional env key, first legitimate keyed API: $5 free credit/mo, 50 qps, simple SERP JSON).
3. DDG `lite`→`html`, **off by default**, enabled only by `SEARCHSPOOL_ALLOW_UNOFFICIAL_SCRAPE=1`; serialized (semaphore 1, ≥1.2 s between starts), stops on Blocked/RateLimited, no CAPTCHA solving/impersonation/proxy rotation, labelled `ddg-unofficial` in results.

Fast mode = sequential chain with early stop; deep mode = parallel over
configured legitimate backends (DDG still self-serializes). P1 may add
Tavily/Exa/Mojeek trait impls respecting per-tier terms (e.g. Mojeek
1-hour cache restriction).

## Consequences

Zero-config installs get a clear setup error, not silently broken
search. The PoC demo path requires one deliberate config step — accepted
honesty over a fragile grey default. Pre-release decision point: keep
DDG opt-in-off (current) vs remove entirely.
