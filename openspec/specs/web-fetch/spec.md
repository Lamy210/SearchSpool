# Capability: web-fetch

## Purpose

SSRF-safe fetching of web pages, with robots.txt policy enforcement,
information-preserving extraction with untrusted-content labelling,
and conditional revalidation of cached pages.

## Requirements

### Requirement: SSRF-safe fetching

The fetcher SHALL: allow only http/https; refuse URLs with embedded
credentials; resolve all addresses and refuse when any is non-globally
routable (incl. IPv4-mapped IPv6); validate IP-literal hosts
identically; connect only to a validated address while preserving
hostname for Host/SNI/cert; process redirects manually (≤5) with full
revalidation per hop; refuse https→http downgrades; send no cookies or
auth headers; use no proxy.

#### Scenario: Metadata address

- **WHEN** a fetch targets `http://169.254.169.254/...` (or a hostname
  resolving to it, or a redirect to it)
- **THEN** the fetch SHALL be refused before connecting, with a generic
  “non-public address” error.

#### Scenario: Private binds in tests/dev

- **WHEN** `allow_private_addrs` is set host-side (never by a tool arg)
- **THEN** loopback fetches MAY proceed (test/dev only).

#### Scenario: Non-globally-routable address categories

- **WHEN** any resolved address is loopback/private/link-local
  (incl. cloud metadata/CGNAT/multicast/broadcast/unspecified/
  documentation/reserved, incl. IPv4-mapped IPv6)
- **THEN** the address SHALL be treated as non-globally routable and
  the fetch SHALL be refused.

### Requirement: Size, timeout, concurrency bounds

Decoded bodies SHALL be capped (default 2 MB, counted post-decompression
while streaming); declared over-cap lengths SHALL be refused early.
Connect, per-request total timeouts SHALL apply; fetch concurrency
SHALL be semaphore-bounded. Only gzip decompression is enabled in PoC.

#### Scenario: A declared over-cap length is refused early

- **WHEN** a response declares a decoded length over the cap
  (default 2 MB, counted post-decompression while streaming)
- **THEN** the fetch SHALL be refused early.

### Requirement: robots.txt policy

When `respect_robots` is on, a successfully fetched robots.txt SHALL be
enforced (longest-match Allow/Disallow, cached per origin). PoC
deviation: robots fetch failures fail open (ADR-0006).

#### Scenario: A disallowed path is refused under robots policy

- **WHEN** `respect_robots` is on, robots.txt was fetched
  successfully, and its longest-match rules disallow the path
- **THEN** the fetch SHALL be refused instead of proceeding.

### Requirement: Extraction that preserves information

Extraction SHALL preserve headings, lists, tables (rows), and code
blocks; SHALL strip script/style/nav/aside/footer/form boilerplate;
SHALL attempt JSON-LD `articleBody` rescue; and SHALL fail explicitly
(no readable text) for script-heavy pages instead of returning
boilerplate.

#### Scenario: Main content is preserved and boilerplate stripped

- **WHEN** a page contains headings, lists, tables, or code blocks
  alongside script/style/nav/aside/footer/form boilerplate
- **THEN** extraction SHALL preserve the headings, lists, table rows,
  and code blocks, strip the boilerplate, and attempt the JSON-LD
  `articleBody` rescue.

### Requirement: Untrusted-content labelling

Fetch output SHALL separate provenance (final URL, title) from the body
and SHALL wrap the body in a per-response unpredictable delimiter
labelled as untrusted data. Tools SHALL be read-only. Labelling SHALL
NOT be represented as eliminating prompt injection.

#### Scenario: Fetched body is wrapped as untrusted data

- **WHEN** a fetch succeeds
- **THEN** the output SHALL separate provenance (final URL, title)
  from the body and wrap the body in a per-response unpredictable
  delimiter labelled as untrusted data.

### Requirement: Threaded overall deadline

Each fetch SHALL have one overall deadline spanning DNS (bounded by
min(5s, remaining)), robots.txt fetching (a slice of the same deadline,
never a fresh one), every redirect hop (per-request timeout =
remaining, recomputed after DNS) and the body-read loop (checked per
chunk). Extraction SHALL run with a wall-clock timeout in a blocking task;
cache writes SHALL be awaited off-reactor (bounded by SQLite busy_timeout
and the overall fetch deadline) before the flight releases.

#### Scenario: Later stages get only the remaining deadline

- **WHEN** DNS, robots.txt fetching, or an earlier redirect hop has
  consumed part of a fetch's overall deadline
- **THEN** later stages SHALL run within the remaining time (robots
  fetch is a slice of the same deadline, per-request timeouts are
  recomputed from the remaining time, and the body-read loop is
  checked per chunk), never a fresh full deadline.

### Requirement: SSRF-preserving connection pooling

HTTP clients SHALL be pooled per (host, validated address) with the
DNS pin bound at client build (`resolve(host, addr)`), so connection
reuse never weakens SSRF validation. Proxies SHALL remain disabled.

#### Scenario: A pooled connection stays pinned to its validated address

- **WHEN** a later fetch reuses a pooled HTTP client for a host
- **THEN** the client SHALL be the one bound at build time to that
  (host, validated address) pair via `resolve(host, addr)`, so reuse
  never weakens SSRF validation.

### Requirement: Fetch and robots singleflight

Concurrent fetches of the same canonical URL SHALL coalesce into one
upstream fetch and extraction. Concurrent robots.txt checks for one
origin SHALL coalesce into one robots fetch.

#### Scenario: Concurrent same-URL fetches coalesce

- **WHEN** the same canonical URL is fetched concurrently, or one
  origin's robots.txt is checked concurrently
- **THEN** they SHALL coalesce into one upstream fetch and extraction,
  or one robots fetch respectively.

### Requirement: Conditional revalidation and Cache-Control

Cached pages SHALL store ETag/Last-Modified. Expired rows SHALL be
revalidated conditionally; a 304 SHALL refresh expiry honoring
`Cache-Control: max-age` (capped by config) and serve the cached copy.
`no-store` responses SHALL NOT be cached.

#### Scenario: An expired page is revalidated conditionally

- **WHEN** a cached page has expired and a conditional revalidation
  returns 304
- **THEN** the cached copy SHALL be served with its expiry refreshed,
  honoring `Cache-Control: max-age` capped by config.

### Requirement: Cache-hit integrity and policy revalidation

Before serving a cached page, the engine SHALL verify the stored final
URL canonicalizes to the row key (else evict and refetch) and SHALL
re-run full policy checks (literal validation, DNS re-resolution
refusing any non-public answer, robots) on both the requested and the
stored final URL.

#### Scenario: A mismatched cached page is evicted and refetched

- **WHEN** a cached page's stored final URL does not canonicalize to
  its row key
- **THEN** the engine SHALL evict the row and refetch instead of
  serving it.

### Requirement: 304 and Vary contract

A 304 carrying `Cache-Control: no-store` SHALL purge the stored copy
and MUST NOT serve it. `no-cache` SHALL force revalidation before use
(zero TTL). New validators/`Vary` on a 304 SHALL update the stored row.
Responses with `Vary: *` SHALL never be served from cache nor
revalidated conditionally.

#### Scenario: A 304 with no-store purges the cached copy

- **WHEN** a 304 response carries `Cache-Control: no-store`
- **THEN** the stored copy SHALL be purged and MUST NOT be served.

### Requirement: RFC 9309 robots outcomes

Robots fetch outcomes SHALL follow RFC 9309 §2.3.1: 2xx parsed/cached;
4xx unavailable -> allow-all (404 cached definitive, 429 uncached);
5xx/network unreachable -> complete disallow (5xx cached briefly,
transport errors for that call only). Documented deviations are limited
to cache durations (ADR-0010).

#### Scenario: A 5xx robots answer disallows the origin

- **WHEN** fetching robots.txt returns 5xx or a network error
- **THEN** the outcome SHALL be complete disallow per RFC 9309
  §2.3.1 (5xx cached briefly; transport errors for that call only).
