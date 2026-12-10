# Changelog

All notable changes to SearchSpool are documented here.
Format follows [Keep a Changelog](https://keepachangelog.com/);
versioning follows SemVer (prerelease suffixes are alpha publishes,
see "Alpha vs formal release gates" in docs/release.md).

## [0.1.0-alpha.1] — prep (not yet tagged)

First public alpha. Preparation only at the time of writing: the tag is
cut after this change merges and `main` CI is green.

### Added

- MCP server surface: `web_search`, `batch_search`, `web_fetch`,
  `cache_stats` (stdio by default, optional Streamable HTTP daemon).
- Search backends: user SearXNG, optional Brave/Tavily (key-gated,
  off by default), opt-in DuckDuckGo scrape (serialized).
- Official-API category backends (keyless): GitHub, crates.io, npm,
  Hex, PyPI, OSV vulnerability lookup; deep-mode fan-out plus fast-mode
  priority fallback when web backends fail.
- Docs routes (deep): llms.txt index and OpenAPI-spec discovery through
  the SSRF-guarded fetcher. Papers routes (deep): arXiv and OpenAlex.
- Reliability (ADR-0014): per-backend circuit breakers (closed/open/
  half-open single probe, exponential cooldown), adaptive token-bucket
  rate limiting (halve on upstream 429, recover on success streaks),
  provider health/breaker state in metrics, stale-if-error serving for
  search and fetch (explicitly marked; transient errors only for fetch).
- Daemon lifecycle: flock singleton, start/stop/status, SIGTERM,
  guarded `/healthz`; doctor/setup/service DX; metrics/observability.
- Bench harness: golden-set evaluation (110 queries, per-category
  breakdown), 30-agent load shape, task simulation, bigdb FTS-vs-naive
  profile; all failures counted in every rate.
- Release pipeline: both-binary builds (macOS ARM64, Linux x86_64), bench
  smoke per host arch, SBOM (cargo-cyclonedx, pinned), SHA256SUMS,
  `actions/attest` provenance; every third-party Action SHA-pinned.

- Intelligent Search Planner (rule-based, no LLM): freshness/exactness
  signals, Context7-style version pins, EN/JA expansions, query
  decomposition; `balanced`/`research` mode tiers; local FTS fallback
  when all web backends fail; BM25F title-weighted local search.

### Security

- SSRF-guarded fetching (resolve-all + pin, per-hop revalidation,
  https→http downgrade refusal), literal-IP and metadata-host blocks.
- Policy-fingerprint cache gating: cached content is only served under
  the trust posture it was fetched with.
- No telemetry; stdout purity in stdio mode; no paid API required.

### Known limitations (alpha)

- Representative live golden/load rates were upstream-throttled during
  development (see docs/benchmark.md); the harness records failures
  honestly rather than excluding them. Formal-release gates are listed
  in docs/release.md.
- 24 h soak not yet run. pub.dev backend deferred (no official search
  API). No JavaScript rendering (extraction returns a clear error).
