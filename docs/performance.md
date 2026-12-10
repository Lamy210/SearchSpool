# Performance targets & status

Targets are provisional product goals from the development brief; status
is updated only from measurements (see `docs/benchmark.md` for method).
“Unverified” means not yet measured under representative conditions —
not passed.

| Metric | Target | PoC measured (2026-12-10, macOS ARM64, release) | Status |
|---|---|---|---|
| Idle RSS | ≤ 80 MB | ~10 MB (`ps` on idle stdio server) | ✅ |
| Working RSS | ≤ 256 MB | not soak-measured; structural caps: 2 MB/page decoded, L1 weighed ~64 MiB pages + ~16 MiB searches, L2 cap 256 MiB with oldest-first eviction, fetch sem 8 / search leaders 16 / per-backend gates 4 | 🟡 unverified |
| Binary size | (lightweight) | 11 MB default features (stdio); `--features http` larger (axum/hyper stack) | ✅ info |
| Cache-hit search P95 | ≤ 20 ms | L1: p95 0.004 ms (n=200, 3 runs). Cold L2 (L1 invalidated per read): p50 0.009 ms, p95 0.012–0.038 ms (n=50 ×3); at 100 MB live DB L1-cold get p95 0.252 ms (2026-12-10 rerun, `bench --bigdb 100`, 794 pages / 105 MB live; SQLite/OS caches warm — disk-cold unmeasured; earlier 0.051 ms superseded) | ✅ (local paths) |
| Fast search P95 | ≤ 2 s | Live local SearXNG (Docker, same machine): cold 235–291 ms (3 runs, EN queries), deep bench 328 ms; ja query 720 ms. WAN/Brave/Tavily latency still unverified | 🟡 verified-local only |
| Default search output | ≤ 1,500 tokens | enforced structurally (estimator conservative: CJK 1 tok/char) | ✅ by construction + tests |
| Token reduction vs raw HTML | ≥ 50% | bench fixture: extracted 96.6% fewer tokens than raw HTML; highlights same (already under budget) | ✅ fixture-specific |
| nDCG@10 vs baseline | ≥ 95% | synthetic 4-case: fused 0.887 vs single-backend 0.436 (ratio 2.03) — **not web evidence**
| Parallel agents | 30 | batch30 identical AND distinct cache queries OK (0.1–0.4 ms local, 3 runs); singleflight coalescing proven vs mock (search 8→1, fetch 8→1, robots 1) | ✅ local; distinct-query live soak ⚠ |
| 24 h continuous | pass | not run | ⚠️ |
| Mandatory API cost | ¥0 | no key required to run; optional Brave key off unless configured | ✅ |

## Alpha claims check (0.1.0-alpha.1 prep)

What the alpha does and does not claim, per the gate table in
`docs/release.md`:

- Claimed (measured locally): idle RSS, cache-hit search latency,
  structural token budgets, extraction token reduction on fixtures,
  local parallel-agent/cache behaviour, FTS-vs-naive profile method.
- Not claimed: representative WAN fast-search P95, live golden/load
  success rates (upstream throttling during development — see
  `docs/benchmark.md`, failures counted), 24 h soak, working-RSS soak.
  These remain formal-release gates, not alpha blockers.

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


## Profiling experiment (2026-12-10): fat LTO + target-cpu=native

Same-condition A/B, 3 bench runs each (macOS ARM64):
- A (current release profile: thin LTO, codegen-units=1): 11.16 MB;
  cache_search p95 0.003–0.004 ms; cold-L2 p50 0.009–0.010 ms;
  FTS 0.17–0.22 ms.
- B (`RUSTFLAGS=-C target-cpu=native` + `--config profile.release.lto="fat"`):
  10.40 MB (−7%); cache_search p95 0.003–0.010 ms; cold-L2 p50 0.009 ms;
  FTS 0.17–0.26 ms — all within run-to-run noise of A.

Decision: **not adopted**. No measurable speedup; `-C target-cpu=native`
would make release binaries non-portable across CPUs, and fat LTO slows
CI builds. SIMD is already exercised inside blake3/zstd/rustls. PGO was
not attempted: the bench hot paths (cache lookups) show no profile where
PGO would plausibly move the needle vs network-dominated search latency;
revisit only with a CPU profile from a live-backend soak.
