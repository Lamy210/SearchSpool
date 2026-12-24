# Tasks — 004 Performance harness

- [x] bench --load-agents (distinct cold queries, percentiles incl. failures)
- [x] bench --bigdb (100MB live DB cold reads + FTS)
- [x] bench --task (search→fetch vs raw baseline, failures counted)
- [x] Live runs recorded in docs/benchmark.md (throttle failures counted, not hidden)
- [ ] Representative load/task numbers — DEFERRED: no Brave API key will be issued; egress IP throttled. Harness works but cannot produce representative numbers without unthrottled network. Accepted as incomplete per user decision 2026-12-23.
- [ ] 24h soak — HARNESS VERIFIED, FULL RUN PENDING SCHEDULING: 30s soak re-run 2026-12-24 with real numbers (11267 ops, 0 errors, 0 fallback WARNs) after fixing a bundled-SQLite FTS5 parser quirk in fetch_grouped (see docs/benchmark.md). Prior "8542 ops" claim retracted as unverified. A continuous 24h run exceeds one heartbeat cycle and needs a scheduled host; not claimed as done.
- [ ] Independent review round for this PR

---
**Disposition (2026-12-24):** `in_review`. Harness verified (30s soak: 11,267 ops, 0 errors; FTS5 parser fix confirmed in eb626dd). Representative load/task numbers deferred per user decision (no Brave API key, egress throttled). Full 24h soak pending scheduled host infrastructure. No further code changes required for this change set; ready for independent review gate.
