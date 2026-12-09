# Tasks — 002 Runtime/DX/Observability

- [x] Metrics: engine/cache/singleflight/pool/backend/token counters, RSS, percentiles (src/metrics.rs)
- [x] Daemon singleton lock + start/stop/status/restart (src/daemon.rs, serve-http)
- [x] Health endpoint + SIGTERM graceful shutdown
- [x] doctor (checks incl. SearXNG reachability, exit-1 on FAIL)
- [x] setup snippets (env refs only, never secret values)
- [x] service install/uninstall (launchd plist, systemd unit, 0600)
- [x] stats CLI (JSON snapshot) + cache_stats tool extension
- [x] Tests: lock stale/alive, service files, snippets, doctor logic, CLI integration (doctor/setup/stats/service)
- [x] Live smoke: daemon start/status/health/stop, second-instance lock refusal, doctor vs dead SearXNG
- [ ] OpenCode real-client connection smoke (manual, next PR or ops runbook)
- [ ] Independent review round for this PR
