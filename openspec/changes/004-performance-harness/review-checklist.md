# Independent Review Checklist — 004 Performance Harness

## Scope
~13.4k lines changed across 17 files. Focus areas below.

## Harness Correctness
- [ ] Failures are counted, not hidden (verify in `src/bench.rs` load/task modes)
- [ ] Percentiles include failure latencies (not just successes)
- [x] `--soak-secs` loop terminates cleanly (verified 2026-12-24, release build:
      `searchspool bench --soak-secs 30` → secs=30 ops=11267 errors=0 pages=501 searches=31
      live_bytes=339968 db_bytes=565248, 0 fallback WARNs. Prior "8542 ops" figure was
      unverified and is retracted. Pre-fix run (8842 ops) exposed a bundled-SQLite FTS5
      parser quirk rejecting quoted "fts"/"OR" as right operand of OR; fixed by
      parenthesizing phrases in fetch_grouped, regression test added.
      See docs/benchmark.md "30s soak + grouped-FTS parser fix (2026-12-24)")
- [ ] Golden test results match documented numbers in `docs/benchmark.md`

## Budget/Deadline Logic
- [ ] Shared wrapper deadline applied (fix at benchmark.md line 244)
- [ ] Subqueries don't each get full deadline (regression: change-006 p95 breach)
- [ ] Mode deadlines: 2.5s/backend, 4s overall (fast mode)
- [ ] Verify `src/budget.rs` implements shared deadline correctly

## Cache-Constraint Persistence (Lane A)
- [ ] Origin `Cache-Control` directives persisted per page row
- [ ] `must-revalidate` and `Vary: *` hard-exclude stale-if-error
- [ ] Private responses never stored
- [ ] Regression tests: `cache_control_directives_parsed`, `must_revalidate_persists_across_put_and_update`, etc.

## FTS Tokenizer Decision
- [ ] Trigram retained per ADR-0003 (measured at benchmark.md line 316)
- [ ] unicode61 disqualified for Japanese (zero hits on unspaced queries)
- [ ] Naive scan slower per query, unranked
- [ ] No tokenizer change shipped; fixture-tested direction only

## Documentation Honesty
- [ ] All throttled-window results recorded as-is
- [ ] "UNVERIFIED" disclosures present for docs rates
- [ ] No fake speedups claimed (AGENTS.md golden rule #5)
- [ ] Before/after protocol established (benchmark.md line 364)

## Known Incomplete Items (Accepted)
- Representative load/task numbers: deferred (no Brave API key, egress throttled)
- 24h soak: harness verified, full run needs scheduled execution
- These do NOT block merge; they are production-validation prerequisites

## Test Coverage
- 72 unit + 26 integration tests (all passing 2026-12-24; +1 grouped-FTS regression test)
- Daemon-lock flake investigation: 23 consecutive passes
- Kernel flock arbitration verified sound

## Files to Review
- `src/bench.rs` — harness implementation
- `src/budget.rs` — deadline logic
- `src/cache.rs` — constraint persistence
- `src/engine.rs` — backend orchestration
- `docs/benchmark.md` — all recorded runs and honest disclosures
- `tests/integration.rs` — regression coverage
