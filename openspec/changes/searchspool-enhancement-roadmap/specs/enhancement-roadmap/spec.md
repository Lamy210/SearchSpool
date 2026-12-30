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

### Requirement: Enhancement roadmap defines phased delivery

The SearchSpool enhancement roadmap SHALL organize work into three priority
phases (P0: Reliability & Core Quality, P1: Developer Search Foundation,
P2: Advanced Search & Retrieval) with explicit task lists per phase.
Each phase SHALL have verifiable completion criteria documented in
tasks.md.

#### Scenario: Roadmap contains all three priority phases

- **WHEN** the enhancement roadmap is validated
- **THEN** it SHALL contain P0 (Reliability & Core Quality), P1 (Developer
  Search Foundation), and P2 (Advanced Search & Retrieval) sections with
  task lists in tasks.md.

#### Scenario: P0 tasks include SearXNG engine-level state management

- **WHEN** P0 tasks are enumerated
- **THEN** they SHALL include SearXNG engine-level state management
  (per-engine circuit breaker, routing weights) as defined in ADR-0007.

### Requirement: Roadmap changes reference architectural decisions

Enhancement roadmap items that introduce new architectural patterns
SHALL reference or create numbered ADRs in docs/adr/. Design decisions
for SearXNG state management, Local Docs Index storage, and agent
fairness SHALL be recorded as ADR-0007, ADR-0008, and ADR-0009
respectively.

#### Scenario: SearXNG engine state references ADR-0007

- **WHEN** the roadmap specifies SearXNG engine-level state management
- **THEN** design.md SHALL reference ADR-0007 for the per-engine
  Circuit Breaker decision.

#### Scenario: Local Docs Index references ADR-0008

- **WHEN** the roadmap specifies Local Docs Index storage
- **THEN** design.md SHALL reference ADR-0008 for SQLite FTS5 as the
  initial storage choice.

### Requirement: Roadmap excludes out-of-scope capabilities

The enhancement roadmap SHALL explicitly exclude multi-tenant external
APIs and heavyweight ML inference from core scope. Optional workers
(browser, OCR) SHALL be architecturally isolated as separate processes.

#### Scenario: Out-of-scope section lists exclusions

- **WHEN** the roadmap proposal is reviewed
- **THEN** it SHALL contain an "Out of Scope" section naming at least
  multi-tenant external API and heavyweight ML inference as excluded.
