# Tasks — 004 Performance harness

- [x] bench --load-agents (distinct cold queries, percentiles incl. failures)
- [x] bench --bigdb (100MB live DB cold reads + FTS)
- [x] bench --task (search→fetch vs raw baseline, failures counted)
- [x] Live runs recorded in docs/benchmark.md (throttle failures counted, not hidden)
- [ ] Representative load/task numbers — BLOCKED: no Brave API key, egress IP throttled (verified 2026-12-10/11). Harness works; needs unthrottled network.
- [ ] 24h soak — READY: cargo toolchain confirmed available (1.92.0). Harness verified (120s smoke passed 2026-12-11). Needs scheduled long run.
- [ ] Independent review round for this PR
