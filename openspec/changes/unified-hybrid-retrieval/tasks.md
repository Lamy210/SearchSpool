# Tasks

## 0 — baseline and decisions
- [ ] Inventory existing OpenSpec and ADR overlap; map roadmap P1/P2 tasks to this change.
- [ ] Freeze Semble/QMD/ripgrep/Filesystem baselines, datasets, hardware and token measurement.
- [ ] Verify candidate crate/model licenses, MSRV, audit, native build, artifact hashes; record ADR and rejection reasons.
## 1 — native search foundation
- [ ] Workspace registration, ignore rules, authorization, quotas and traversal tests.
- [ ] Versioned source/chunk catalog and legacy local_docs import without destructive migration.
- [ ] Tree-sitter code chunks, Markdown/OpenSpec chunks, exact identifiers and Japanese tokenizer comparison.
- [ ] FTS5 baseline and Tantivy PoC; select by measured quality/size.
- [ ] Model registry, offline inference, static/dense embedding comparison.
- [ ] Exact vector baseline and ANN PoC; verify recall and resource use.
- [ ] Hybrid RRF, dedup, token-bounded output and MCP search.
- [ ] Incremental generations, tombstones, crash recovery, cache invalidation.
## 2 — precision
- [ ] Cross encoder evaluation and explicit degraded mode.
- [ ] Symbol graph, SCIP/LSP import, find_related, confidence and bounded expansion.
- [ ] Japanese cross-language retrieval evaluation.
## 3 — corpus expansion
- [ ] Git history/diffs, multiple repositories and revision filters.
- [ ] PDF/Office parsers with bounded resource use and source coordinates.
- [ ] Web cache integration with retention and transport policy separation.
## 4 — context and operations
- [ ] Scoped expiring context references and read_context/context_search.
- [ ] Local log ingestion and RTK-like deterministic filters preserving failures.
- [ ] Optional features, resource scheduler, metrics, doctor and rollback documentation.
## 5 — release gates
- [ ] Human-reviewed held-out evaluation and ablation; publish measured results.
- [ ] Security regression, crash/disk-full, 30 agents and 24h soak.
- [ ] cargo fmt --check; cargo clippy --all-targets -- -D warnings; cargo test; cargo run --release -- bench; cargo audit; optional feature/platform matrix.
- [ ] Validate OpenSpec and review architecture lane before implementation. All tasks remain unchecked in design PR.