# Security model

SearchSpool runs with the user’s privileges and network position, fetches
attacker-controlled URLs, and returns their content to an LLM that holds
other tools. Assets at risk: LAN/cloud-metadata services, environment
secrets, host availability, and the agent’s subsequent actions.

## Threats → mitigations (implemented in PoC unless marked)

| # | Threat | Mitigation | Residual risk |
|---|---|---|---|
| 1 | SSRF to private/loopback/link-local (169.254.169.254)/CGNAT/doc/reserved, incl. v4-mapped v6, IP-literal hosts | scheme allowlist (http/https), credentials-in-URL refused; resolve **all** A/AAAA, refuse if **any** non-global (explicit IANA-range table in `fetch.rs`); literals validated identically | DNS answers can still be attacker-influenced for *public* IPs — that is the intended fetch function |
| 2 | DNS-rebinding TOCTOU | connect only to a validated address via reqwest `resolve(host, addr)`; hostname retained for Host/SNI/cert | pinning void if a proxy re-resolves → proxies disabled in fetcher (`no_proxy`); documented, not hidden |
| 3 | Redirect SSRF / downgrade | manual redirect loop (≤5), full revalidation per hop, https→http refused, no auth/cookies ever forwarded | redirect to a *public* attacker URL is allowed by design (user/agent asked to fetch the chain) |
| 4 | robots.txt | enforced when robots.txt is successfully fetched (200), cached per origin (1 h TTL, size-capped), longest-match Allow/Disallow with `*`/`$` patterns, checked on the initial URL **and every redirect hop**; fresh cache hits re-check policy before serving (literal-IP + full DNS re-resolution refusing any non-public answer + robots, on BOTH requested and stored final URLs). ONLY exception: stale-if-error (ADR-0014) serves an *expired*, same-policy-fingerprint copy when live revalidation fails transiently — explicitly marked in output, ≤7 days old, stored URL literal-validated, no network call made; explicit robots disallows never serve stale | RFC 9309 outcomes implemented (ADR-0010 supersedes the robots part of ADR-0009): 200 parsed/cached 1h; 4xx (incl. 401/403) unavailable -> allow-all (404 cached definitive, 429 uncached transient); 5xx unreachable -> complete disallow cached 300s; transport errors -> complete disallow for that call only, never cached. Per-hop recheck implemented. Disable with `SEARCHSPOOL_RESPECT_ROBOTS=0` (operator opt-out only) |
| 5 | Indirect prompt injection | content labelled UNTRUSTED with a per-response **random** delimiter (BLAKE3 of time+counter — page authors cannot predict it); provenance (final URL/title) outside the delimited body; server instructions; tools are read-only; extraction strips script/style/hidden boilerplate | labelling is probabilistic (delimiting ≪ datamarking in published work) and **cannot eliminate** injection. The enforceable boundary is client-side approval for sensitive sibling-tool calls — SearchSpool cannot enforce that; operators must |
| 6 | Cache poisoning/confusion | keys = BLAKE3(length-prefixed canonical components: normalised query/lang/category/count/mode + policy/provider fingerprints; final canonical URL for pages); errors never cached; L1 entries carry DB expiry (never outlive rows); prune also evicts L1+FTS; `Cache-Control: no-store` responses are never cached; `max-age` honoured (capped by config TTL); expired rows revalidate conditionally (ETag/Last-Modified, 304 refresh) and may degrade to marked stale-if-error copies on transient failure only (≤7 days old, same policy fingerprint — see row 4 / ADR-0014) | a *shared daemon* serving mutually-distrustful users would need per-tenant keys — out of scope (single-user tool), documented |
| 7 | DoS: huge/slow/decompression bombs, parser bombs | decoded-byte streaming cap 2 MB (post-decompression count), declared-length pre-check, gzip only (no brotli/zstd decoding in PoC), ONE overall deadline threaded through DNS (≤5s slice), robots (same deadline, never restarted), every hop (per-request timeout = remaining, recomputed after DNS) and per-chunk body checks; fetch semaphore 8 with bounded queue wait; backend JSON/HTML bodies capped (1 MB APIs / 2 MB DDG); connection pool keyed by (host, validated addr) so reuse cannot weaken pinning; extraction in `spawn_blocking` with caller wall-clock timeout; DB writes awaited in `spawn_blocking` (bounded by overall deadline + SQLite busy_timeout) | extraction is wall-clock bounded for the CALLER (10s timeout releases it), but the blocking parse task itself cannot be cancelled mid-flight (tokio limitation) — a pathological page can still burn one blocking-pool thread until it finishes; DOM depth >100 skips Readability and the walker caps recursion at 64 with iterative collection beyond it, bounding OUR stack risk. Residual: dom_smoothie internals on deep-but-≤100 pages (P1: fuzz/parse budget) |
| 8 | Secret leakage | keys only via env; never logged; errors map upstream failures to closed generic kinds (no upstream bodies, no reqwest Display — which embeds request URLs incl. query strings; verified by regression test); backend HTTP client disables env proxies | search *queries* themselves go to the configured backend — see privacy row |
| 9 | Dependency vulnerabilities | exact-pinned `Cargo.lock` committed; CI runs `cargo audit` + clippy `-D warnings`; minimal features (rustls, no native-tls, rmcp without chrono per RUSTSEC-2026-0543) | audit is reactive (known advisories only); `cargo vet`/SBOM in P1 |
| 10 | Supply chain (“rug pull” via floating installs) | README installs pin a built binary, never `@latest`/`npx -y`; releases built in CI from tags (P1: SHA256SUMS now, sigstore/SLSA later — see roadmap) | pre-1.0: no signed releases yet; build from source for trust |
| 11 | DNS-rebinding against the HTTP daemon | loopback bind default; Host allowlist + Origin allowlist middleware on /mcp (403) and Host/Origin guard on /healthz (counts-only, atomics-only snapshot — no DB lock, no backend URLs, no policy detail); bearer token **required** for any non-loopback bind (startup refuses otherwise); stdio default has no network listener at all | token comparison is length-guarded constant-time-ish (length leaks only); no TLS termination in-process — non-loopback binds REQUIRE a TLS-terminating reverse proxy (token is plaintext over plain HTTP); /healthz is unauthenticated by design (liveness only — deploy accordingly) |
| 13 | Tor transport (opt-in) | off by default; only `socks5h://` loopback IP-literal proxy accepted (`socks5://` local-DNS leak refused); `Proxy::all` clients in a separate pool/semaphore, never `.no_proxy()` fallback — unreachable/invalid Tor fails closed; no local DNS resolution in Tor mode (remote resolution is the feature); tor setting joins the policy fingerprint so Tor/clearnet caches never mix; robots/redirect/size/deadline guards retained; no automated onion search (Ahmia ToS) — user-initiated onion fetches only | resolved-IP SSRF pinning is impossible through a proxy and not claimed for Tor mode; exit-node DNS trust is the operator's tor configuration |
| 12 | Privacy by design | telemetry off; minimal identifying UA; no cookies; tracking params stripped from canonical URLs/results | **queries leave the machine** to your SearXNG’s engines or Brave’s API; fetched URLs reveal client IP/UA to arbitrary sites. Self-hosted SearXNG is the truly local path |

## Tool-surface invariants

Tools are read-only (`web_search`, `batch_search`, `web_fetch`,
`cache_stats`). There is deliberately **no** tool argument that can relax
security posture: `allow_private_addrs`, `respect_robots`, backend keys
and the HTTP token are host-side configuration only. A prompt-injected
page therefore gains nothing destructive from *this* server; risk shifts
to sibling servers in the same client, which is why server instructions
tell agents to treat delimited content as data.

## Honest limits

- Prompt-injection labelling reduces but cannot eliminate indirect
  injection; keyword “filters” are advisory heuristics only (none claimed).
- SSRF pinning is void through an HTTP proxy (disabled in the fetcher).
- robots.txt is a crawler courtesy, not access control.
- `cargo audit` cannot flag a brand-new malicious release; pinned
  versions + reproducible CI builds are the proactive half (roadmap P1).
- TLS fingerprinting by upstream bot protection may block legitimate
  fetches (we do not impersonate browsers to evade it).

| 13 | Daemon singleton/stop identity confusion | flock-based singleton lock (kernel-arbitrated; lock file never unlinked while held); `daemon stop` verifies the pid's command line looks like searchspool serve-http before signalling and refuses otherwise; pidfile is advisory only | pid reuse with a look-alike cmdline is theoretically possible same-user — residual accepted for a single-user tool |
| 14 | Secrets persisted into OS service files | systemd: secrets split out of the unit into a separate 0600 `secrets.env` created atomically (mode set at open), referenced via EnvironmentFile; launchd: plist itself created atomically 0600 (no world-readable window), errors propagated. HTTP token/API keys/credentialed SearXNG URLs are classified secret | service files are still plaintext at rest (0600, same-user) — protect home directory/backups accordingly |

Report issues per `SECURITY.md` (GitHub Security Advisories).
