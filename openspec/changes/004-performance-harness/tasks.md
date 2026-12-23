# Tasks — 004 Performance harness

- [x] bench --load-agents (distinct cold queries, percentiles incl. failures)
- [x] bench --bigdb (100MB live DB cold reads + FTS)
- [x] bench --task (search→fetch vs raw baseline, failures counted)
- [x] Live runs recorded in docs/benchmark.md (throttle failures counted, not hidden)
- [ ] Representative load/task numbers — DEFERRED: no Brave API key will be issued; egress IP throttled. Harness works but cannot produce representative numbers without unthrottled network. Accepted as incomplete per user decision 2026-12-23.
- [ ] 24h soak — IN PROGRESS: cargo 1.96.1 available. Harness verified (120s smoke passed 2026-12-11). Running now.
- [ ] Independent review round for this PR
