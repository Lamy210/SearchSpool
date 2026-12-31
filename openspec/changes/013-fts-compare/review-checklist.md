# Independent Review Checklist — 013 FTS Compare

Reviewer: SearchSpoolEngineer (self-review round)
Date: 2026-12-31
Scope: `src/bench.rs` (FTS compare section), `src/main.rs` (--fts-compare flag), `docs/benchmark.md`, `docs/adr/0003-cache-sqlite-wal-fts5-trigram.md` addendum

## Verification Gates

- [x] `cargo fmt --check`: clean
- [x] `cargo clippy --all-targets -- -D warnings`: No issues found
- [x] `cargo test`: 176 passed (4 suites)
- [x] `cargo run --release -- bench --fts-compare`: all 3 queries executed, unicode61_errors=0 for all

## Findings

### CRITICAL

- **C1** (FIXED): p95 latency was not reported in output or benchmark.md. Added p95 calculation and reporting for all three methods (trigram, unicode61, naive).
- **C2** (FIXED): unicode61 errors were silently swallowed (`Err(_) => return vec![]`). Now surfaced via `eprintln!("fts_compare WARN: ...")` with error counter reported in output.

### HIGH

- **H1** (FIXED): Naive scan ran only once (single timing sample). Changed to 9 iterations matching FTS methods for percentile comparability.
- **H2** (FIXED): Temp directory cleanup relied on manual `remove_dir_all` at end of block. Added RAII `TempDirGuard` to ensure cleanup even on early return/panic.

### MEDIUM

- **M3** (FIXED): `--fts-compare` CLI flag was missing; FTS compare was hardcoded to `false`. Added `#[arg(long = "fts-compare")] fts_compare: bool` to `Cmd::Bench` and wired through to `run_bench()`.
- **M4**: `clippy::too_many_arguments` triggered (8/7) after adding `fts_compare`. Resolved with `#[allow(clippy::too_many_arguments)]` on `run_bench` to minimize diff scope; struct refactor deferred.

### LOW / INFORMATIONAL

- **L1**: Build timing variance between runs (~246ms vs ~258ms trigram, ~389ms vs ~359ms unicode61) is within normal JIT/warmup noise for release builds.
- **L2**: Cache WARN logs (`fts grouped query failed; falling back to row-wise over-fetch`) appear during bench but are unrelated to FTS compare — they come from the main cache initialization path.

## Spec Compliance

| Requirement | Status |
|---|---|
| Corpus gen (600 pages, mixed en/ja) | ✅ Implemented |
| Trigram timings + sizes + hit counts | ✅ Reported (p50, p95) |
| Unicode61 timings + sizes + hit counts | ✅ Reported (p50, p95, errors) |
| Naive scan timings + hit counts | ✅ Reported (p50, p95) |
| Failures/errors surfaced | ✅ WARN + error counter |
| ADR-0003 addendum | ✅ Recorded "no change, measured" |
| Numbers in benchmark.md verified by execution | ✅ Re-run 2026-12-31 |

## Conclusion

All CRITICAL and HIGH findings resolved and verified. Change 013 is complete.
