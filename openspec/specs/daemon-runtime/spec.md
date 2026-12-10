# Capability: daemon-runtime

## Purpose

Operable long-lived daemon: singleton HTTP serving with lifecycle
commands and OS service registration, plus privacy-safe
health/metrics and doctor/setup DX commands.

## Requirements

### Requirement: Singleton daemon lock

`serve-http` SHALL acquire an exclusive lock file in the cache
directory before binding. A second instance SHALL fail fast naming the
holder pid. Stale locks whose pid is dead SHALL be reclaimed.

#### Scenario: Second daemon instance

- **WHEN** a daemon already holds the lock and another starts
- **THEN** the second SHALL exit nonzero with an "already running" error.

### Requirement: Daemon lifecycle commands

`daemon start|stop|status|restart` SHALL manage a detached daemon
(logs to `daemon.log`, pidfile `daemon.pid`). Stop SHALL send SIGTERM
with a bounded grace period before SIGKILL. The daemon SHALL handle
SIGTERM gracefully (drain in-flight requests).

#### Scenario: Stop escalates after bounded grace

- **WHEN** `daemon stop` is issued
- **THEN** SIGTERM SHALL be sent with a bounded grace period before SIGKILL, and the daemon SHALL drain in-flight requests on SIGTERM.

### Requirement: OS service registration

`service install` SHALL generate a launchd plist or systemd user unit
invoking `serve-http` with the configured address and SEARCHSPOOL_*
environment, written with owner-only permissions. Loading the service
is opt-in (`--load`).

#### Scenario: Service unit owner-only; loading opt-in

- **WHEN** `service install` generates a launchd plist or systemd user unit
- **THEN** it SHALL invoke `serve-http` with the configured address and SEARCHSPOOL_* environment, SHALL be written with owner-only permissions, and loading SHALL require `--load`.

### Requirement: Health endpoint

`GET /healthz` SHALL be Host/Origin-guarded (no token — liveness only)
and SHALL return counts-only JSON (status, version, backend kinds,
headline counters) served from in-memory atomics — no DB queries, no
process spawns, no queries/URLs/secrets/policy detail. The full
metrics snapshot is available locally via `stats` and the
`cache_stats` tool.

#### Scenario: Health endpoint leaks nothing

- **WHEN** `GET /healthz` is called
- **THEN** counts-only JSON (status, version, backend kinds, headline counters) SHALL be returned from in-memory atomics — no DB queries, no process spawns, and no queries/URLs/secrets/policy detail.

### Requirement: Doctor and setup

`doctor` SHALL report pass/warn/fail checks (version, cache
writability, backend configuration, live SearXNG reachability, daemon
state, robots/SSRF posture) and exit nonzero on any FAIL. `setup`
SHALL print or write OpenCode/Claude config snippets referencing
environment variables by name, never secret values.

#### Scenario: Doctor exits nonzero on FAIL

- **WHEN** any doctor check (version, cache writability, backend configuration, live SearXNG reachability, daemon state, robots/SSRF posture) FAILs
- **THEN** `doctor` SHALL report pass/warn/fail and exit nonzero; `setup` snippets SHALL reference environment variables by name, never secret values.

### Requirement: Privacy-safe observability

The `stats` CLI and `cache_stats` tool SHALL expose counters
(cache L1/L2 hits, singleflight leaders/followers/promotions,
per-backend ok/fail + latency percentiles, rate-limit rejections,
HTTP pool hits/size, token sums, RSS) and SHALL NOT record queries,
URLs, headers, or secret values.

#### Scenario: Stats expose counters only

- **WHEN** `stats` CLI or the `cache_stats` tool is requested
- **THEN** counters (cache hits, singleflight leaders/followers/promotions, per-backend ok/fail + latency percentiles, HTTP pool, token sums, RSS) SHALL be exposed, and queries, URLs, headers, and secret values SHALL NOT be recorded.
