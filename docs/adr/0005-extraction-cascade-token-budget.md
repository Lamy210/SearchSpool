# ADR-0005: Extraction cascade + query-conditioned token budgets

Status: accepted. Date: 2026-12-10.

## Decision

Extraction (`src/extract.rs`) is a Trafilatura-inspired cascade:
Readability candidate (dom_smoothie) ⇄ semantic `<article>/<main>`
candidate (structural richness — code fences/headings — can override a
boilerplate-heavy Readability pick) → JSON-LD `articleBody` rescue →
best-of. Output is token-cheap markdown-ish text: links as text only,
`<pre>` fenced, tables as `a | b` rows, lists/headings preserved.

Selection: split prose >300 tokens at sentence boundaries (never code
or tables), score blocks by query terms (CJK bigrams; heading/code
bonuses), greedy-select under a hard token budget keeping the opening
block, restore order, join gaps with `[...]`. Empty query = head slice
with `offset` paging. Budgets: search 1,500 / fetch 3,000 tokens by
default, estimator conservative (CJK ≈1 tok/char).

## Rationale / consequences

Trafilatura-family leads upstream benches but the best Rust ports carry
an MSRV-1.98 conflict (rust-trafilatura) or unverified maintenance;
dom_smoothie is maintained and MIT. A/B on our own golden corpus in P1
before switching. Japanese extraction quality is unverified for *every*
extractor surveyed — ja thresholds are char-based and the golden set
stratifies ja explicitly. JS-heavy pages fail explicitly (“no readable
text”); boilerplate-as-content is never fabricated.
