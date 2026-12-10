## ADDED Requirements

### Requirement: Circuit breaker and provider health

Each backend SHALL have a circuit breaker (closed/open/half-open with a single probe and exponential cooldown) in a provider health manager, exposed in metrics/health snapshots and traces (`circuit_open`).

#### Scenario: Open circuit sheds load

- **WHEN** a backend repeatedly fails and its breaker opens
- **THEN** further calls SHALL be shed until cooldown, then a single half-open probe SHALL test recovery.

### Requirement: Adaptive token-bucket rates

Per-provider token-bucket rates SHALL halve on upstream 429 and recover gradually on success streaks, within per-provider floors/caps.

#### Scenario: 429 halves the rate

- **WHEN** an upstream returns 429
- **THEN** that provider’s bucket rate SHALL halve and SHALL recover only gradually on later successes.

### Requirement: Fast-mode official fallback and category backends

When all web backends fail or return nothing in fast mode, official registry/GitHub APIs SHALL be tried before failing. Deep `docs` SHALL include llms.txt/OpenAPI discovery and deep `papers` SHALL include arXiv/OpenAlex (keyless official APIs); pub.dev remains deferred.

#### Scenario: Official APIs rescue a failed fast search

- **WHEN** all web backends fail for a github/packages query
- **THEN** official registry/GitHub APIs SHALL be tried before the search fails.
