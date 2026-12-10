## ADDED Requirements

### Requirement: Planner intent, version, and expansion

A pure-function planner SHALL infer intent/freshness/exactness signals and versions per Context7 rules (version adjacent to a product name is a strong pin; bare trailing integer weak; migration-construction versions suppressed), and SHALL add supplementary EN/JA expansions only — the original query SHALL always execute unchanged.

#### Scenario: Exact queries are not decomposed

- **WHEN** a query is an exact phrase or error code
- **THEN** decomposition SHALL be skipped and the original query executed unchanged.

### Requirement: Planner mode tiers and subquery fan-out

`Mode` SHALL add `Balanced`/`Research` tiers (subquery caps 2/3/4; one shared overall deadline per mode: Balanced/Deep = deep overall, Research = 1.5x deep overall) alongside unchanged `fast`/`deep`. Deep/Research planner subqueries SHALL fuse through existing RRF as separate ranked lists.

#### Scenario: Subquery caps respected

- **WHEN** a compound query runs in Balanced mode
- **THEN** at most 2 subqueries SHALL fan out within the shared deadline.
