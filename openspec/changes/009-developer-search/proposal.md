# Change 009: Developer search — package-to-docs resolver + sitemap/llms-full discovery

## Why

Technical queries should not depend solely on general web engines:
registry metadata already names each package's official docs. A
resolver that turns `serde crates docs` into the canonical docs URL
(and similar for npm/PyPI/Hex) keeps developer search working when
SearXNG engines suspend (observed repeatedly in change 005/006 runs).

## What changes

- `pkg-docs` backend (deep `packages` only): extract (ecosystem?,
  package name) from the query; query registry metadata endpoints
  (crates.io crate detail, npm `latest` doc, PyPI JSON info, Hex
  package meta) and emit documentation/homepage/repository URLs as
  results (`source="pkg-docs"`). All endpoints are keyless official
  APIs through the existing plain client with capped reads.
- llms.txt backend: fall back to `/llms-full.txt` when `/llms.txt`
  yields no links, then to `/sitemap.xml` URL discovery (best-effort
  `<loc>` scan, query-term scored) — all through the SSRF-guarded
  Fetcher with existing caps.

## Non-goals

Lockfile parsing (needs project context the tool API lacks);
symbol/code search via SCIP (separate research); fetching README/
CHANGELOG bodies (web_fetch already covers URL-known cases).
