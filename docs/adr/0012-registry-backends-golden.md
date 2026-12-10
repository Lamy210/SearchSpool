# ADR-0012: Official registry backends (deep packages mode) and golden-set evaluation

Status: accepted. Date: 2026-12-11. Research basis: live-verified
official API shapes (2026-12-10, see docs/research.md "Package registry
APIs").

## Decision

- **Packages deep mode** fans out to official, keyless registry APIs in
  addition to crates.io: npm (`registry.npmjs.org/-/v1/search`), Hex
  (`hex.pm/api/packages`, User-Agent required, payload capped),
  PyPI (exact-name JSON lookup — PyPI has no public search API), and
  OSV (`api.osv.dev/v1/query`, exact package+version/ecosystem lookup
  only, never free-text). Each is a `SearchBackend` with generic typed
  errors; per-provider token buckets (crates 1/s per data-access
  policy, Hex 100/min, GitHub 10/min) bound upstream load.
- **pub.dev deferred**: there is no official pub.dev search API
  (`/api/packages?q=` ignores `q`; `/api/search` is undocumented and
  returns names only). We do not build on undocumented endpoints.
- **GitHub** repository search stays deep-only for `github` intent
  (unauthenticated 10/min search bucket).
- **Golden evaluation**: `tests/golden/queries.jsonl` (110 queries:
  en/ja × docs/github/packages/papers + versioned) drives
  `bench --golden`, scoring hit@10 against expected authoritative
  domains, version-match rate for `doc_version` queries, and latency
  over ALL attempts (failures counted, redirector links resolved via
  HEAD before judging). The runner paces queries (default 500 ms):
  upstream engines suspend under bursts (observed live).

## Consequences

Packages deep searches return first-party registry metadata even when
general web engines are unavailable (observed live: registries stayed
responsive while SearXNG engines were suspended). OSV only answers
when an ecosystem hint token is present in the query; otherwise it
returns Empty without a network call. Golden hit rates measured from
rate-limited egress are labelled non-representative (see benchmark).
