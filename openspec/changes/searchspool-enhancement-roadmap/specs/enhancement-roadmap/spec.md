## ADDED Requirements

### Requirement: SearchSpool Enhancement Roadmap tracking

The project SHALL maintain a structured enhancement roadmap with P0/P1/P2
priority tiers covering reliability, developer search foundation, and
advanced retrieval capabilities. Each tier SHALL have explicit task
tracking in `tasks.md` with completion status.

#### Scenario: Roadmap change validates under strict mode

- **WHEN** `openspec validate searchspool-enhancement-roadmap --type change --strict` is run
- **THEN** validation SHALL pass with at least one delta containing
  properly formatted requirements and scenarios

#### Scenario: P0 reliability items are tracked

- **WHEN** the roadmap is active
- **THEN** P0 items (SearXNG engine state management, budget tracking,
  provenance metadata, version-aware filtering, parallel load test,
  security regression tests) SHALL be listed in `tasks.md` with
  per-subtask completion indicators
