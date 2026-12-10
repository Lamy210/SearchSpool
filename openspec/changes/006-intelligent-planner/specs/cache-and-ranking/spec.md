## ADDED Requirements

### Requirement: Local FTS fallback and BM25F

When fan-out yields zero lists and no stale search entry exists, local FTS5 hits (`search_pages`) SHALL be served marked `[local-fts-fallback]` within budget; freshness-planned queries SHALL skip both stale and FTS serving. `search_pages` SHALL use title-weighted `bm25(pages_fts, 0.0, 2.0, 1.0)`.

#### Scenario: Total web failure falls back locally

- **WHEN** every web backend fails and no stale entry exists
- **THEN** local FTS hits SHALL be served marked `[local-fts-fallback]` within budget.
