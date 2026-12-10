## ADDED Requirements

### Requirement: Package-to-docs resolver

The `pkg-docs` backend (deep `packages` only) SHALL extract (ecosystem, package name) from the query, query keyless official registry metadata (crates.io detail, npm `latest` doc, PyPI JSON info, Hex meta, all with capped reads), and emit documentation/homepage/repository URLs as results with `source="pkg-docs"`.

#### Scenario: Package query resolves official docs URL

- **WHEN** a query names a package and ecosystem
- **THEN** the resolver SHALL emit its official docs/homepage/repository URLs as results.

### Requirement: llms-full and sitemap discovery

The llms.txt backend SHALL fall back to `/llms-full.txt` when `/llms.txt` yields no links, then to best-effort `sitemap.xml` `<loc>` discovery scored by query terms — all through the SSRF-guarded fetcher with existing caps.

#### Scenario: llms-full fallback used

- **WHEN** `/llms.txt` yields no links
- **THEN** the backend SHALL try `/llms-full.txt`, then sitemap discovery.
