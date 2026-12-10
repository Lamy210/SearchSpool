# Change 012: Section-level FTS index + version-aware pkg-docs + Docs-arm resolver

## Why

Docs-category live success was 1/130 in throttled windows because
general web engines were empty; official routes (registries, docs
sites) are the resilient path. Two gaps: (1) the local FTS index
stores whole pages, diluting BM25 for long docs; (2) pkg-docs
resolves only latest-version doc links and only under Packages.

## What changes

- Section/chunk FTS: `put_page_full` indexes paragraph-packed chunks
  (≤2000 chars, ≤64/page) as separate FTS rows; `search_pages`
  dedups canonicals preserving BM25 order. Whole-page rows from older
  DBs keep working until re-put (mixed granularity, documented).
- pkg-docs version-aware: planner strong-version in query adds
  versioned doc links (docs.rs/{crate}/{ver}, npmjs version page,
  PyPI versioned JSON metadata, hexdocs {pkg}/{ver}/).
- pkg-docs joins the Docs deep arm (in addition to Packages), so
  docs-intent queries naming a package resolve official docs even
  when web engines return nothing.

## Non-goals

Lockfile reading (no project context in MCP surface; version hints
already come from queries); changing page storage format (chunks are
index-only); heading-structure parsing beyond paragraph packing.
