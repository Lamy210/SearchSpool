## ADDED Requirements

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
