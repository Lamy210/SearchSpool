# Tasks — 006 Intelligent Planner

- [x] `src/planner.rs`: intent/freshness/exactness/version signals (Context7 rules), EN/JA expansion table, decomposition (mode-capped 2/3/4 subqueries, original retained); unit tests per rule
- [x] `Mode::{Balanced, Research}` tiers (MCP enum additive; budgets table); compat tests (fast/deep unchanged)
- [x] Deep/Research subquery fan-out fused via RRF; exact queries skip decomposition (integration test with mock)
- [x] Local FTS fallback on total web failure (marked, budgeted, policy-safe); integration test (seeded pages + dead backend)
- [x] BM25F title weights in `search_pages`; fixture sweep recorded in benchmark.md (keep only if no regression)
- [x] Golden rerun (per-category, failures counted); requirements/performance docs updated
- [ ] Independent review round
