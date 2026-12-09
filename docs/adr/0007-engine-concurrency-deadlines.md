# ADR-0007: Engine concurrency, backpressure, strict deadlines, adaptive fan-out

Status: accepted. Date: 2026-12-10. Supersedes parts of ADR-0006 (deadline accounting).

## Decision

**Concurrency gates (in `src/engine.rs` / `src/fetch.rs`):**
- Search leaders hold one of `search_concurrency` (default 16) slots;
  followers waiting on singleflight hold none. Queue wait is bounded
  (`queue_timeout_secs`, default 3s — below the 4s fast overall deadline so the backpressure error is reachable in both modes) → retryable backpressure error.
- Per-backend gates: non-serialized backends ≤ `backend_concurrency`
  (default 4) concurrent calls; serialized backends 1. Gate wait shares
  the call's deadline; timeout surfaces as a typed rate-limit.
- Fetch (pages + robots alike) ≤ 8 concurrent raw fetches in the fetcher,
  permit held only around each hop's request+body (robots checks run
  before acquiring, so nested robots fetches cannot deadlock the pool).
- Batch search: ≤32 queries, semaphore 8, results in query order,
  ~12k-token total output cap enforced at assembly (headers included).

**Deadlines are threaded, never restarted:** one overall deadline per
fetch spans DNS (min(5s, remaining)), robots fetch (min(parent, 5s)
slice of the *same* deadline), every redirect hop (per-request timeout
= remaining budget, recomputed after DNS), and the body-read loop
(checked per chunk). Search: per-backend + overall deadlines bound both
fan-out and singleflight waits. Extraction runs in `spawn_blocking`
with a wall-clock timeout (the blocking task itself cannot be cancelled
mid-parse — tokio limitation, documented); page-cache writes likewise
run bounded in `spawn_blocking`.

**Singleflight leader resilience:** if a leader is cancelled while
followers wait, the cell completes with a `LEADER_CANCELLED` sentinel
and one follower is promoted to re-execute. A cancelled leader therefore
costs at most one duplicate execution, never a poisoned key.

**Adaptive fan-out:** per-backend EWMA latency + success/failure counts
update on every call. Fast mode orders legitimate backends by learned
success rate then latency (config order breaks ties; serialized/
unofficial backends always last by policy). Deep mode terminates early
once ≥2 backends succeeded and ≥2×count hits are collected (deep mode asks each backend for 2×count, clamped to 20 per-backend ceilings, so the threshold is reachable with 2–3 backends).

## Consequences

Worst-case latencies become sums of bounded pieces instead of
multiplicative blowups (review M3/M8/M10). Stats are in-process only
(reset on restart); ordering changes are trace-visible
(`backend_trace`). Deep-mode early exit trades a possible long-tail
backend's contribution for latency — recorded in trace as
`deep_early_exit` for honesty in benchmarking.
