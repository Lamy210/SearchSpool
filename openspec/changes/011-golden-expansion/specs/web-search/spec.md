## ADDED Requirements

### Requirement: Golden dataset expansion and diversity metrics

`tests/golden/queries.jsonl` SHALL grow from 110 to ~220 queries (existing ids/expectations untouched; expected domains official/canonical only). The golden runner SHALL additionally report mean unique-domain count per ok query and official hit rate (hits/total), with no denominator changes.

#### Scenario: Existing expectations preserved

- **WHEN** the expanded dataset is evaluated
- **THEN** original 110 ids SHALL keep their expectations and denominators SHALL be unchanged.
