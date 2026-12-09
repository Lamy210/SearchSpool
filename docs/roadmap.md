# Roadmap

Status per item: ✅ done · 🟡 partial · ❌ not done · ⚠ unverified live.
Detail and evidence mapping: `docs/requirements.md`.

## P0 — concurrency, deadlines, integrity, limits (2026-12-10, this PR)

- ✅ Engine-wide parallel control (search sem 16), per-backend rate gates (4 / serialized 1), backpressure queue timeouts, fetch sem 8 incl. robots
- ✅ Strict threaded deadlines: DNS ≤ min(5s, remaining) → robots (same deadline slice) → hops (per-request remaining) → body chunks → extraction caller-timeout → DB writes awaited (busy_timeout-bounded). Blocking-parse cancellation is caller-release only (tokio limitation, documented)
- ✅ Cache-hit integrity: final-URL canonical check + evict, full DNS+robots revalidation on requested AND stored URLs, literal filter for local-FTS fusion
- ✅ Hard limits: query ≤1000 chars, URL ≤4096 chars, batch ≤32, budgets clamped (search ≤8000 / fetch ≤12000)
- ✅ Whole-output token budgets incl. headers/errors/wrappers; URLs never truncated (over-budget hits dropped with omission note)

## P1-1 — pooling, singleflight, cache revalidation (this PR)

- ✅ SSRF-preserving connection pool (keyed by host+validated addr, pin at build)
- ✅ Fetch singleflight + robots singleflight (proven: 8-way concurrency → 1 page fetch, 1 robots fetch)
- ✅ Singleflight leader promotion when leader cancelled with followers waiting
- ✅ Conditional GET (ETag/Last-Modified, 304 touch), Cache-Control max-age honoured, no-store never cached
- ✅ Provider fingerprint in search keys; page provider column; fetch/dedup keys separated
- ✅ SQLite transactions (page+FTS atomic) + capacity eviction (256 MiB cap, oldest-first)
- 🟡 Dedicated SQLite worker thread — not done; bounded `spawn_blocking` writes + mutex serialisation instead (ADR-0008)
- ✅ Adaptive fan-out (EWMA ordering, serialized-last policy) + deep early termination (traced)
- ✅ Bench: L1 / cold-L2 / 30-agent identical+distinct / ja fixture / live-search flag (failures counted)

## P1-2 — measure & harden (next)

- ❌ Golden set: 40–60 pooled frozen queries (en/ja strata, qrels, snippets); sweep RRF k / MMR λ / signals ablation
- ⚠ Live SearXNG+Brave+Tavily latency (fast P95 vs 2s target; deadlines may move with data)
- ❌ Cold-cache behaviour at 100MB+ DB scale; 24h soak; working-set RSS under load
- 🟡 Tavily live verification (needs a key); Mojeek/Exa backends ❌
- ✅ Deep-mode early-exit traced mock test (this PR); pool-hit instrumentation ❌
- Security follow-ups: charset-aware decode (Shift_JIS etc. currently lossy), dom_smoothie internals on ≤100-deep pages, redirect-target robots on cache hits already covered

## P2 — routing, languages, distribution, profiling

- ✅ Query router (intent inference) + `doc_version` versioned-docs search
- 🟡 Japanese: trigram FTS + CJK bigrams + ja fixture ✅; Lindera pre-tokenisation ❌ (dictionary size gate, ADR-0003); ja golden-set extraction F1 ❌
- 🟡 Daemon/distribution: Streamable HTTP daemon ✅; Unix-socket daemon ❌; OpenCode config+CLI documented ✅; release workflow (tags → binaries+SHA256SUMS) ✅ file, ⚠ unexecuted until first tag; musl/static targets ❌
- ✅ Profiling decision: fat LTO + target-cpu=native measured (3 runs A/B) — binary −7%, speed within noise → not adopted; PGO not attempted (no hot profile); revisit with live soak profile
- ❌ Tantivy (only if measured gains justify), MinHash/LSH corpus dedup, PDF extraction (after HTML fuzzing), datamarking opt-in, sigstore/SLSA signing
