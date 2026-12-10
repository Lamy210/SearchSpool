## ADDED Requirements

### Requirement: Stale-if-error serving

On transient upstream errors only, an expired cached copy SHALL be served (search: same cache key incl. policy fingerprint, marked in output, within budget; fetch: policy/literal checks retained, live DNS/robots revalidation skipped by design).

#### Scenario: Transient error serves marked stale copy

- **WHEN** refresh fails with a transient upstream error
- **THEN** the expired copy SHALL be served and marked, never for policy/literal violations.
