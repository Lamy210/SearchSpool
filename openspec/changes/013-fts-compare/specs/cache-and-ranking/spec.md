## ADDED Requirements

### Requirement: FTS tokenizer comparison bench

`bench --fts-compare` SHALL build a deterministic mixed en/ja corpus (600 synthetic pages) into the chunked engine cache (trigram), a temp unicode61 FTS5 DB, and a naive-scan baseline over one identical corpus, reporting build ms, index bytes, query p50/p95, and en/ja substring hits. No production tokenizer SHALL change.

#### Scenario: Identical corpus across tokenizers

- **WHEN** the comparison runs
- **THEN** all three indexes SHALL be built from the same corpus and errors SHALL be surfaced, not hidden.
