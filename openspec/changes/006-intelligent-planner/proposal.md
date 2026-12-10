# Change 006: Intelligent Search Planner + local FTS fallback + BM25F

## Why

SearchSpool currently executes the caller's query verbatim through a
fixed fast/deep shape. Live data (change 005) shows failures are
dominated by upstream behavior; a planner that (a) understands intent,
freshness and versioning, (b) expands/decomposes compound queries, and
(c) degrades to the local FTS index when every web backend fails
raises recall without any extra LLM/GPU/paid dependency.

## What changes

- Rule-based planner (`src/planner.rs`, pure functions):
  - intent signals beyond today's category router: freshness
    (today/latest/news/changelog/year cues), exactness (quoted phrase,
    error code, code span), compound structure (compare X vs Y,
    semicolons, coordinated entities).
  - version detection per Context7 rules: version adjacent to a
    product name (`Next.js 16`, `v12`, `MySQL 5.7`) = strong pin;
    bare trailing integer = weak; version inside a migration
    construction (`upgrade from X to Y`) suppressed.
  - expansion: small static EN/JA synonym/acronym table
    (k8s↔kubernetes, js↔javascript, 認証↔auth…) producing
    *supplementary* variants; the original query is always executed
    unchanged (never rewrite-replace).
  - budgets: `Mode` gains `Balanced` and `Research` tiers mapping to
    (subquery caps 2/3/4 with one shared overall deadline per mode:
    Balanced/Deep = deep overall, Research = 1.5x deep overall). Existing `fast`/`deep` values unchanged (MCP compat).
- Deep/Research execution: planner subqueries (≤3) run against the web
  chain; results fuse through existing RRF (each subquery's list is a
  separate ranked list). Skipped for exact/error-code queries.
- Local FTS fallback: when fan-out yields zero lists *and* no stale
  search entry exists, serve local FTS5 hits (`search_pages`) marked
  `[local-fts-fallback]`, within budget. Never in Fast mode for
  general queries unless all web backends failed (same condition).
- BM25F: FTS5 `bm25(pages_fts, 2.0, 1.0)` title-weighted (title column
  first) — swept in bench micro-fixture; weight kept only if the
  fixture ranking does not regress.

## Non-goals

LLM planning/synthesis; SPLADE/ColBERT/dense retrieval (see
docs/research.md verdicts); changing MCP tool names/params (only
additive enum values); network calls in the planner itself.
