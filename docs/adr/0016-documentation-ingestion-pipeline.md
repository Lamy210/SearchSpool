# ADR-0016: Documentation Ingestion Pipeline

## Status
Accepted (2026-12-30)

## Context
The P1 roadmap requires a documentation ingestion pipeline that discovers,
fetches, extracts, and indexes external documentation (project docs, API
references, release notes) into the `local_docs` SQLite FTS5 index so agents
can search it offline.

Building blocks already exist:
- **Discovery**: `backend::llmstxt::parse_llms_txt()` and `parse_sitemap()`
  implement the llms.txt → sitemap fallback chain.
- **Fetching**: `fetch::Fetcher` provides SSRF-guarded HTTP with robots.txt
  enforcement and DNS pinning.
- **Extraction**: `extract::extract_html()` uses Readability + heuristic
  cascade for HTML; `fetch::decode_body()` handles charset normalization.
- **Storage**: `local_docs::ingest()` performs batch upsert into FTS5 with
  SHA-256 content hashing for dedup.

What was missing is the **orchestrator** that wires these together.

## Decision
Add `ingest_from_origin()` and `discover_urls()` as public async functions
in `src/local_docs.rs`. The pipeline is:

```
origin URL
  → discover_urls() [llms.txt → llms-full.txt → sitemap.xml]
  → fetch each page via Fetcher (SSRF-guarded, robots-enforced)
  → extract_html() for HTML, raw text for non-HTML
  → LocalDoc::new() (auto-hashes, timestamps)
  → ingest() (batch upsert into FTS5)
```

### Bounded crawling
- `MAX_PAGES_PER_INGEST = 64` caps the number of pages fetched per call.
  This prevents unbounded crawling from large sitemaps while covering typical
  documentation sets.
- Child sitemap recursion is limited to 3 levels (matching `LlmsTxtBackend`).

### Error handling
- Individual page fetch/extraction failures are logged via `tracing::warn!`
  and skipped. The pipeline never aborts on a single bad page.
- Discovery misses (no llms.txt, no sitemap) return 0 ingested docs — not
  an error. This matches the origin-scoped Empty semantics of `LlmsTxtBackend`.

### Source labeling
- Every ingested `LocalDoc` carries a caller-supplied `source` string
  (e.g. `"tokio-docs"`, `"rust-std"`) and optional `doc_version`.
- GitHub Releases integration is deferred to a follow-up slice (will use
  `source = "github-release"`).

### Module placement
These functions live in `local_docs.rs` rather than a new module because they
produce `LocalDoc` values and call `ingest()`. They depend on `fetch`, `extract`,
and `backend::llmstxt` — all sibling modules accessible via `crate::`.

## Consequences
- Agents can now programmatically ingest a documentation site into the local
  FTS5 index for offline search.
- The pipeline reuses existing SSRF guards and extraction cascades — no new
  security surface.
- The 64-page cap means very large sites need multiple targeted origins or a
  future pagination mechanism.
- GitHub Releases ingestion is not yet implemented; tracked as a follow-up
  task in the roadmap.
