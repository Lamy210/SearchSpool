# Change 002: Runtime daemon, DX commands, observability

## Why

Post-merge hardening: make the existing Streamable HTTP transport
operable as a shared long-lived daemon (singleton, lifecycle, OS
service registration), add doctor/setup/stats DX commands, and add
privacy-safe metrics (cache/flight/backend/pool/token/RSS) without
changing MCP tool compatibility or security defaults.

## What changes

- `src/daemon.rs`: singleton lock, start/stop/status, launchd/systemd
  unit generation, doctor checks, config snippets.
- `src/metrics.rs`: counters/snapshots, RSS, percentiles.
- Engine/cache/singleflight/fetcher counters; `cache_stats` tool
  extended (backward-compatible prefix), `stats` CLI (JSON),
  `/healthz` endpoint, SIGTERM graceful shutdown.
- No new dependencies; axum `json` feature enabled for the health route.
