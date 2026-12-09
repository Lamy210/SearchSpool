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
