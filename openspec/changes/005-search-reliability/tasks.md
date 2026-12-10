# Tasks — 005 Search Reliability

- [x] Circuit breaker + health manager (unit state-machine tests, integration circuit_open trace)
- [x] Adaptive token-bucket rates (halve on 429, recover on streaks; unit tests)
- [x] Fast-mode official-API fallback for github/packages categories
- [x] Stale-if-error search (same-key, marked, budgeted) + fetch (transient errors only)
- [x] llms.txt + OpenAPI discovery backends (deep docs) + parse tests + mock integration
- [x] arXiv + OpenAlex backends (deep papers) + parse tests
- [x] Golden per-category metrics in runner output
- [x] FTS vs naive-scan profile in bigdb bench (OSS comparison note in research.md)
- [x] Release workflow SHA-pinned actions; alpha gate table + CHANGELOG + version bump
- [x] OpenCode live multi-session verification (manual, recorded honestly)
- [x] Live golden/load/task/bigdb reruns recorded in docs/benchmark.md
- [x] Independent review round (2 rounds; round-1 blockers C1/H1/H2/H3 fixed, round-2 approve-with-nits)
