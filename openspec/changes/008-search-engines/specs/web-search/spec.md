## ADDED Requirements

### Requirement: Additional opt-in search engines

Mwmbl SHALL register only when `SEARCHSPOOL_ENABLE_MWMBL=1` (optional key); Mojeek only with `SEARCHSPOOL_MOJEEK_API_KEY`; Marginalia only with the operator’s own `SEARCHSPOOL_MARGINALIA_API_KEY` (shared public key never shipped). All SHALL join the adaptive chain behind token buckets (mwmbl 1/s, mojeek 4/s, marginalia 2/s), and keys SHALL be env-only, never in names/traces/errors.

#### Scenario: Unconfigured engines stay off

- **WHEN** no enable flag or key is set for an engine
- **THEN** that engine SHALL NOT be registered or queried.
