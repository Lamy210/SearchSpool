# Performance targets & status

Targets are provisional product goals from the development brief; status
is updated only from measurements (see `docs/benchmark.md` for method).
“Unverified” means not yet measured under representative conditions —
not passed.

| Metric | Target | PoC measured (2026-12-10, macOS ARM64, release) | Status |
|---|---|---|---|
| Idle RSS | ≤ 80 MB | ~10 MB (`ps` on idle stdio server) | ✅ |
| Working RSS | ≤ 256 MB | not soak-measured; structural caps: 2 MB/page decoded, L1 weighed ~64 MiB pages + ~16 MiB searches, fetch semaphore 8 | 🟡 unverified |
| Binary size | (lightweight) | 11 MB default features (stdio); `--features http` larger (axum/hyper stack) | ✅ info |
| Cache-hit search P95 | ≤ 20 ms | < 0.05 ms L1 p95 (bench, n=200, run-varying); FTS over cached pages 0.73 ms single-shot (1 page, in-memory DB) | ✅ (local path only) |
| Fast search P95 | ≤ 2 s | mock-backend only; requires live SearXNG/Brave measurement | ⚠️ unverified |
| Default search output | ≤ 1,500 tokens | enforced structurally (estimator conservative: CJK 1 tok/char) | ✅ by construction + tests |
| Token reduction vs raw HTML | ≥ 50% | bench fixture: extracted 96.6% fewer tokens than raw HTML; highlights same (already under budget) | ✅ fixture-specific |
| nDCG@10 vs baseline | ≥ 95% | synthetic corpus: fused 0.691 vs single-backend 0.591 (ratio 1.17) — **not web evidence** | 🟡 golden set P1 |
| Parallel agents | 30 | batch of 30 cache queries OK (0.1 ms local); singleflight coalescing proven against mock upstream (8→1) | ✅ local; upstream-parallel soak P1 |
| 24 h continuous | pass | not run | ⚠️ |
| Mandatory API cost | ¥0 | no key required to run; optional Brave key off unless configured | ✅ |

## Where time goes (design intent)

Search latency is dominated by the upstream backend (network), not by
SearchSpool: fast mode stops at the first backend yielding `count` hits
(2.5 s per-backend / 4 s overall deadlines); deep mode caps at 8 s per-backend / 10 s overall. Local
work — cache lookup, RRF/MMR over ≤50 hits, extraction of ≤2 MB pages in
`spawn_blocking` — is milliseconds by construction and bench-verified for
the cache paths. SIMD/PGO/LTO: release profile already uses thin LTO +
codegen-units=1 (measured binary above); PGO is a P2 experiment gated on
a same-condition A/B.

## Regression discipline

Every performance claim needs: same fixture/corpus before+after, failures
counted, accuracy reported alongside speed, machine/build recorded.
`searchspool bench` is the offline regression harness; live-backend
numbers belong in `docs/benchmark.md` with the backend and date named.
