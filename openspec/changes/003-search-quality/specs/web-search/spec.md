## ADDED Requirements

### Requirement: Official registry backends in deep packages mode

Deep searches with `packages` intent SHALL include official registry
backends (crates.io, npm, Hex, PyPI exact lookup) alongside configured
web backends, each behind its provider token bucket. OSV SHALL be
queried only as an exact package(+version, ecosystem) lookup when the
query carries an ecosystem hint, and SHALL NOT be used as free-text
search. pub.dev SHALL NOT be queried via undocumented endpoints.

#### Scenario: OSV queried only as exact lookup

- **WHEN** a deep `packages` search runs, and the query carries an ecosystem hint
- **THEN** official registry backends (crates.io, npm, Hex, PyPI exact lookup) SHALL be included behind provider token buckets, OSV SHALL be an exact package(+version, ecosystem) lookup only, and pub.dev SHALL NOT be queried via undocumented endpoints.

### Requirement: Golden-set evaluation harness

`bench --golden <path>` SHALL evaluate a JSONL query set (en/ja,
categories, optional doc_version, expected domains) against the
configured backends, reporting success count, hit@10 over successful
queries, version-match rate, and latency over ALL attempts (failures
included and counted). Redirector result URLs SHALL be resolved
before judging hits.

#### Scenario: Golden run counts failures in latency

- **WHEN** `bench --golden <path>` evaluates a JSONL query set
- **THEN** success count, hit@10 over successful queries, version-match rate, and latency over ALL attempts (failures included and counted) SHALL be reported, with redirector URLs resolved before judging hits.
