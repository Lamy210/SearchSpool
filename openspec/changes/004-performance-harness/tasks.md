# Tasks — 004 Performance harness

- [x] bench --load-agents (distinct cold queries, percentiles incl. failures)
- [x] bench --bigdb (100MB live DB cold reads + FTS)
- [x] bench --task (search→fetch vs raw baseline, failures counted)
- [x] Live runs recorded in docs/benchmark.md (throttle failures counted, not hidden)
- [ ] Representative load/task numbers (needs unthrottled egress or Brave API key)
- [ ] 24h soak (harness exists via --soak-secs; long run not executed)
- [ ] Independent review round for this PR
