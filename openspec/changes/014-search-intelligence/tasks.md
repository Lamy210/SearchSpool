# Tasks — 014 Search intelligence

- [x] planner::prf_expansion pure fn + unit tests (stopwords, query-term exclusion, <2 terms -> None)
- [x] Config prf_enabled (env SEARCHSPOOL_PRF, default off) + engine extra fan-out in leader (non-Fast only, failure-tolerant, traced)
- [x] Integration: PRF on => extra mock fan-out; off => single
- [x] Bench: family_hits attribution in golden summary
- [ ] Independent review round
