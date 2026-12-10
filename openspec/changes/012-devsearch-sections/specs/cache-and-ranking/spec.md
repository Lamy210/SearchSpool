## ADDED Requirements

### Requirement: Section-level FTS index

`put_page_full` SHALL index paragraph-packed chunks (≤2000 chars, ≤64/page) as separate FTS rows, and `search_pages` SHALL dedup canonicals preserving BM25 order. Whole-page rows from older databases SHALL keep working until re-put.

#### Scenario: Chunk rows deduplicated by canonical

- **WHEN** multiple chunks of one page match a query
- **THEN** the canonical URL SHALL appear once, preserving BM25 order.
