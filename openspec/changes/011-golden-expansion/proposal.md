# Change 011: Golden dataset expansion (110 -> ~220) + diversity/official metrics

## Why

The 110-query set underweights packages/papers/versioned strata and
cannot measure source diversity or official-source rate. Expanding
coverage (en/ja docs, registries, papers, OSS, versioned) makes
per-category rates statistically meaningful once upstream windows
allow representative runs.

## What changes

- `tests/golden/queries.jsonl`: append ~110 queries (existing 110
  untouched, ids preserved): docs en/ja, packages (crates/npm/PyPI/
  Hex), papers (arXiv-titled), github repos, versioned docs.
  Expected domains are official/canonical homes only.
- Bench golden output gains: unique-domain count per ok query
  (mean), official-source hit rate (hit whose matched domain is in
  the query's expect_domains — already implied by hit; reported as
  official_rate = hits/total), and per-category stale counts already
  present. No denominator changes.

## Non-goals

Changing existing 110 expectations; claiming representative rates
while upstream throttles (runs recorded honestly per window).
