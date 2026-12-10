# ADR-0011: Shared daemon lifecycle, DX commands, and metrics

Status: accepted. Date: 2026-12-11.

## Context

Postmerge hardening needs the HTTP transport usable as a long-lived
shared daemon for many agents, operable without reading source:
singleton enforcement, start/stop/status, OS service registration,
doctor/setup/stats commands, and privacy-safe observability.

## Decision

- **Singleton:** `serve-http` acquires an exclusive lock file
  (`daemon.lock` in the cache dir, containing the pid). A second
  instance fails fast naming the holder pid. Stale locks (dead pid)
  are reclaimed. `daemon start` spawns the daemon detached
  (process-group detached, logs to `daemon.log`, pidfile `daemon.pid`);
  `stop` sends SIGTERM (5s grace, then SIGKILL); the daemon handles
  SIGTERM gracefully (drain + cancellation-token cancel).
- **Trust boundary:** the daemon is single-user: every client shares
  one cache namespace keyed by the policy fingerprint. This is safe
  only because bind defaults to loopback and non-loopback requires a
  bearer token (existing ADR-0006 guards, unchanged). Multi-tenant
  separation remains out of scope and is documented as such.
- **Health:** `GET /healthz` on the same listener is Host/Origin
  guarded (no token — liveness only) and served from in-memory atomics
  (no DB lock, no subprocess): backend *kinds* only, headline counters.
  It never includes queries, URLs, backend endpoints, or policy detail.
  The full metrics snapshot is available locally via `stats` (which
  merges the running daemon's health when present) and the
  `cache_stats` MCP tool.
- **DX:** `doctor` (pass/warn/fail checks incl. live SearXNG
  reachability, exit 1 on any FAIL), `setup` (prints/writes OpenCode
  and Claude config snippets referencing env vars by name, never
  secret values), `service install/uninstall` (launchd plist /
  systemd user unit generation with 0600 perms; `--load` optional,
  generation is the tested default), `stats` (JSON metrics snapshot).
- **Metrics:** in-process atomic counters only — engine totals,
  L1/L2 cache hits, singleflight leaders/followers/promotions,
  per-backend ok/fail + EWMA + latency samples (p50/p95/p99 from a
  256-sample ring), rate-limit rejections, HTTP pool hits/misses/size,
  token in/out sums, RSS via /proc or ps. One new direct dependency: `libc` (flock/pid signalling; already transitive).

## Consequences

Operators can run one daemon for all local agents (the "spool") with
observable saturation (gates, pool, flight coalescing) instead of
guessing. Lock arbitration is kernel flock (no pid-text TOCTOU);
stale locks self-heal (flock is free once the holder dies);
pid reuse is guarded by cmdline identity checks before signalling.
