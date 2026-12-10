## ADDED Requirements

### Requirement: Opt-in PRF expansion and family attribution

`SEARCHSPOOL_PRF=1` (default off) SHALL add, in Balanced/Deep/Research, one extra fan-out with an RM3-lite expansion from preliminary top-3 hits (frequent non-stopword terms, query terms excluded; trace `prf:extra_fanout`); expansion failure SHALL never fail the search. The golden runner SHALL report per-source-family hit attribution (`family_hits=[...]`, first matching result credited).

#### Scenario: PRF off by default

- **WHEN** `SEARCHSPOOL_PRF` is unset
- **THEN** no expansion fan-out SHALL run and search behavior SHALL be unchanged.
