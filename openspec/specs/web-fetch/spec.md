# Capability: web-fetch

## Purpose

SSRF-safe fetching of web pages, with robots.txt policy enforcement,
information-preserving extraction with untrusted-content labelling,
PDF text extraction, and conditional revalidation of cached pages.

## Requirements

### Requirement: SSRF-safe fetching

The fetcher SHALL: allow only http/https; refuse URLs with embedded
credentials; resolve all addresses and refuse when any is non-globally
routable (any non-globally-routable category incl. IPv4-mapped IPv6;
see Scenario); validate IP-literal hosts identically; connect only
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

#### Scenario: Non-globally-routable address categories

- **WHEN** any resolved address is loopback/private/link-local (incl. cloud metadata/CGNAT/multicast/broadcast/unspecified/documentation/reserved, incl. IPv4-mapped IPv6)
- **THEN** the address SHALL be treated as non-globally routable and the fetch SHALL be refused.

### Requirement: Size, timeout, concurrency bounds

Decoded bodies SHALL be capped (default 2 MB, counted post-decompression
while streaming); declared over-cap lengths SHALL be refused early.
Connect, per-request total timeouts SHALL apply; fetch concurrency
SHALL be semaphore-bounded. Only gzip decompression is enabled in PoC.

#### Scenario: Over-cap bodies refused early

- **WHEN** a body’s declared or decoded length exceeds the cap (default 2 MB, counted post-decompression while streaming)
- **THEN** the fetch SHALL be refused early, connect/per-request timeouts SHALL apply, and fetch concurrency SHALL be semaphore-bounded.

### Requirement: robots.txt policy

When `respect_robots` is on, a successfully fetched robots.txt SHALL be
enforced (longest-match Allow/Disallow, cached per origin). PoC
deviation: robots fetch failures fail open (ADR-0006).

#### Scenario: Robots disallow enforced when fetched

- **WHEN** `respect_robots` is on and robots.txt was fetched successfully
- **THEN** longest-match Allow/Disallow SHALL be enforced, cached per origin (PoC deviation: robots fetch failures fail open, ADR-0006).

### Requirement: Extraction that preserves information

Extraction SHALL preserve headings, lists, tables (rows), and code
blocks; SHALL strip script/style/nav/aside/footer/form boilerplate;
SHALL attempt JSON-LD `articleBody` rescue; and SHALL fail explicitly
(no readable text) for script-heavy pages instead of returning
boilerplate.

#### Scenario: Extraction keeps structure, strips boilerplate

- **WHEN** extraction runs on a page
- **THEN** headings, lists, tables (rows), and code blocks SHALL be preserved, and script/style/nav/aside/footer/form boilerplate SHALL be stripped.

### Requirement: Untrusted-content labelling

Fetch output SHALL separate provenance (final URL, title) from the body
and SHALL wrap the body in a per-response unpredictable delimiter
labelled as untrusted data. Tools SHALL be read-only. Labelling SHALL
NOT be represented as eliminating prompt injection.

#### Scenario: Body wrapped as untrusted data

- **WHEN** fetch output is returned to a tool caller
- **THEN** provenance (final URL, title) SHALL be separate from the body, the body SHALL be wrapped in a per-response unpredictable delimiter labelled as untrusted data, and tools SHALL remain read-only.

### Requirement: Threaded overall deadline

Each fetch SHALL have one overall deadline spanning DNS (bounded by
min(5s, remaining)), robots.txt fetching (a slice of the same deadline,
never a fresh one), every redirect hop (per-request timeout =
remaining, recomputed after DNS) and the body-read loop (checked per
chunk). Extraction SHALL run with a wall-clock timeout in a blocking task;
cache writes SHALL be awaited off-reactor (bounded by SQLite busy_timeout
and the overall fetch deadline) before the flight releases.

#### Scenario: One deadline spans all fetch phases

- **WHEN** a fetch proceeds through DNS, robots.txt, redirect hops, and the body-read loop
- **THEN** one overall deadline SHALL bound every phase — robots fetching gets a slice of the same deadline, never a fresh one, and per-request timeout equals the remaining time.

### Requirement: SSRF-preserving connection pooling

HTTP clients SHALL be pooled per (host, validated address) with the
DNS pin bound at client build (`resolve(host, addr)`), so connection
reuse never weakens SSRF validation. Proxies SHALL remain disabled.

#### Scenario: Pooled client retains validated-address pin

- **WHEN** a pooled HTTP client is reused for a host
- **THEN** it SHALL connect only to the validated address pinned at client build (`resolve(host, addr)`), and proxies SHALL remain disabled.

### Requirement: Fetch and robots singleflight

Concurrent fetches of the same canonical URL SHALL coalesce into one
upstream fetch and extraction. Concurrent robots.txt checks for one
origin SHALL coalesce into one robots fetch.

#### Scenario: Concurrent same-URL fetches coalesce

- **WHEN** concurrent fetches target the same canonical URL, or concurrent robots.txt checks target one origin
- **THEN** they SHALL coalesce into one upstream fetch/extraction (one robots fetch).

### Requirement: Conditional revalidation and Cache-Control

Cached pages SHALL store ETag/Last-Modified. Expired rows SHALL be
revalidated conditionally; a 304 SHALL refresh expiry honoring
`Cache-Control: max-age` (capped by config) and serve the cached copy.
`no-store` responses SHALL NOT be cached.

#### Scenario: 304 refreshes expiry and serves cached copy

- **WHEN** an expired cached page is revalidated and the origin answers 304
- **THEN** expiry SHALL refresh honoring `Cache-Control: max-age` (capped by config) and the cached copy SHALL be served; `no-store` responses SHALL NOT be cached.

### Requirement: Cache-hit integrity and policy revalidation

Before serving a cached page, the engine SHALL verify the stored final
URL canonicalizes to the row key (else evict and refetch) and SHALL
re-run full policy checks (literal validation, DNS re-resolution
refusing any non-public answer, robots) on both the requested and the
stored final URL.

#### Scenario: Stored final URL mismatch evicts entry

- **WHEN** a cached page’s stored final URL does not canonicalize to the row key
- **THEN** the entry SHALL be evicted and refetched, after full policy checks (literal validation, DNS re-resolution, robots) re-run on both the requested and stored final URL.

### Requirement: 304 and Vary contract

A 304 carrying `Cache-Control: no-store` SHALL purge the stored copy
and MUST NOT serve it. `no-cache` SHALL force revalidation before use
(zero TTL). New validators/`Vary` on a 304 SHALL update the stored row.
Responses with `Vary: *` SHALL never be served from cache nor
revalidated conditionally.

#### Scenario: 304 with no-store purges stored copy

- **WHEN** a 304 carries `Cache-Control: no-store`
- **THEN** the stored copy SHALL be purged and MUST NOT be served; `no-cache` SHALL force revalidation, and `Vary: *` responses SHALL never be served from cache nor revalidated conditionally.

### Requirement: RFC 9309 robots outcomes

Robots fetch outcomes SHALL follow RFC 9309 §2.3.1: 2xx parsed/cached;
4xx unavailable -> allow-all (404 cached definitive, 429 uncached);
5xx/network unreachable -> complete disallow (5xx cached briefly,
transport errors for that call only). Documented deviations are limited
to cache durations (ADR-0010).

#### Scenario: Robots 5xx or network error disallows

- **WHEN** robots.txt fetch returns 5xx or a transport error
- **THEN** complete disallow SHALL apply (5xx cached briefly; transport errors for that call only), while 2xx is parsed/cached and 4xx falls back to allow-all (404 cached definitive, 429 uncached).
