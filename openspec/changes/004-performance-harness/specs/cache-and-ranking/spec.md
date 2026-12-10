## ADDED Requirements

### Requirement: Performance harness modes

`bench --load-agents N` SHALL run N concurrent cold distinct queries through the engine and report latency percentiles over all attempts; `bench --bigdb <MB>` SHALL grow a file-backed cache to the target size and report cold page/FTS timing; `bench --task <query>` SHALL report search-then-fetch-top-hit totals versus the raw HTML token baseline. No production-path behavior SHALL change.

#### Scenario: Failures counted, never hidden

- **WHEN** a harness run encounters failed requests
- **THEN** they SHALL be counted in totals and percentiles, never excluded.
