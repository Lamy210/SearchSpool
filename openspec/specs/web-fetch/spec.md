# Capability: web-fetch

## Requirements

### Requirement: SSRF-safe fetching

The fetcher SHALL: allow only http/https; refuse URLs with embedded
credentials; resolve all addresses and refuse when any is non-globally
routable (loopback/private/link-local incl. cloud metadata/CGNAT/
multicast/broadcast/unspecified/documentation/reserved, incl.
IPv4-mapped IPv6); validate IP-literal hosts identically; connect only
to a validated address while preserving hostname for Host/SNI/cert;
process redirects manually (≤5) with full revalidation per hop; refuse
https→http downgrades; send no cookies or auth headers; use no proxy.

#### Scenario: Metadata address

- **WHEN** a fetch targets `http://169.254.169.254/...` (or a hostname
  resolving to it, or a redirect to it)
- **THEN** the fetch SHALL be refused before connecting, with a generic
  “non-public address” error.

#### Scenario: Private binds in tests/dev

- **WHEN** `allow_private_addrs` is set host-side (never by a tool arg)
- **THEN** loopback fetches MAY proceed (test/dev only).

### Requirement: Size, timeout, concurrency bounds

Decoded bodies SHALL be capped (default 2 MB, counted post-decompression
while streaming); declared over-cap lengths SHALL be refused early.
Connect, per-request total timeouts SHALL apply; fetch concurrency
SHALL be semaphore-bounded. Only gzip decompression is enabled in PoC.

### Requirement: robots.txt policy

When `respect_robots` is on, a successfully fetched robots.txt SHALL be
enforced (longest-match Allow/Disallow, cached per origin). PoC
deviation: robots fetch failures fail open (ADR-0006).

### Requirement: Extraction that preserves information

Extraction SHALL preserve headings, lists, tables (rows), and code
blocks; SHALL strip script/style/nav/aside/footer/form boilerplate;
SHALL attempt JSON-LD `articleBody` rescue; and SHALL fail explicitly
(no readable text) for script-heavy pages instead of returning
boilerplate.

### Requirement: Untrusted-content labelling

Fetch output SHALL separate provenance (final URL, title) from the body
and SHALL wrap the body in a per-response unpredictable delimiter
labelled as untrusted data. Tools SHALL be read-only. Labelling SHALL
NOT be represented as eliminating prompt injection.

### Requirement: Threaded overall deadline

Each fetch SHALL have one overall deadline spanning DNS (bounded by
min(5s, remaining)), robots.txt fetching (a slice of the same deadline,
never a fresh one), every redirect hop (per-request timeout =
remaining, recomputed after DNS) and the body-read loop (checked per
chunk). Extraction SHALL run with a wall-clock timeout in a blocking task;
cache writes SHALL be awaited off-reactor (bounded by SQLite busy_timeout
and the overall fetch deadline) before the flight releases.

### Requirement: SSRF-preserving connection pooling

HTTP clients SHALL be pooled per (host, validated address) with the
DNS pin bound at client build (`resolve(host, addr)`), so connection
reuse never weakens SSRF validation. Proxies SHALL remain disabled.

### Requirement: Fetch and robots singleflight

Concurrent fetches of the same canonical URL SHALL coalesce into one
upstream fetch and extraction. Concurrent robots.txt checks for one
origin SHALL coalesce into one robots fetch.

### Requirement: Conditional revalidation and Cache-Control

Cached pages SHALL store ETag/Last-Modified. Expired rows SHALL be
revalidated conditionally; a 304 SHALL refresh expiry honoring
`Cache-Control: max-age` (capped by config) and serve the cached copy.
`no-store` responses SHALL NOT be cached.

### Requirement: Cache-hit integrity and policy revalidation

Before serving a cached page, the engine SHALL verify the stored final
URL canonicalizes to the row key (else evict and refetch) and SHALL
re-run full policy checks (literal validation, DNS re-resolution
refusing any non-public answer, robots) on both the requested and the
stored final URL.

### Requirement: 304 and Vary contract

A 304 carrying `Cache-Control: no-store` SHALL purge the stored copy
and MUST NOT serve it. `no-cache` SHALL force revalidation before use
(zero TTL). New validators/`Vary` on a 304 SHALL update the stored row.
Responses with `Vary: *` SHALL never be served from cache nor
revalidated conditionally.

### Requirement: RFC 9309 robots outcomes

Robots fetch outcomes SHALL follow RFC 9309 §2.3.1: 2xx parsed/cached;
4xx unavailable -> allow-all (404 cached definitive, 429 uncached);
5xx/network unreachable -> complete disallow (5xx cached briefly,
transport errors for that call only). Documented deviations are limited
to cache durations (ADR-0010).
