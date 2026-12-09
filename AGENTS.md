# AGENTS.md — SearchSpool development rules

SearchSpool is a fast, lightweight, local-first Web search MCP server
(Rust, single binary). It is fully independent of the Schnee series.

## Golden rules

1. **Read before editing.** Open the file(s) you will touch and the
   relevant OpenSpec/ADR docs first.
2. **Spec-driven.** Behaviour changes start in `openspec/` (proposal +
   delta spec) and, for irreversible/architectural choices, an ADR in
   `docs/adr/`. Implementation follows the spec, not vice versa.
3. **Persist findings.** Research conclusions, benchmark numbers and
   decisions go into `docs/` files in the same change — never leave
   them only in agent chat/context.
4. **Verify with execution.** `cargo test`, `cargo clippy`,
   `cargo fmt --check` and the benchmark harness must pass before a
   change is called done. Never report unverified numbers as facts.
5. **No fake speedups.** Benchmarks use identical conditions before/
   after; failed requests count as failures, not exclusions. Speed
   gained by dropping accuracy requires an nDCG/information-retention
   check (see `docs/benchmark.md`).
6. **Minimal dependencies.** Prefer stdlib and already-vetted crates.
   A new dependency needs a note in the PR (maintenance, license,
   size) and `cargo audit` clean.
7. **Security defaults on.** No telemetry by default. Untrusted web
   content is wrapped and labelled; fetching must pass SSRF guards
   (`docs/security.md`).
8. **No paid API / GPU / extra LLM required.** Optional backends that
   need a key must be off unless the user configures them.
9. **Stdout is sacred** in stdio MCP mode: logs go to stderr only.
10. **Small PRs, one lane each.** See lane ownership below; do not
    rewrite another lane's files in the same PR without coordination.

## Lanes (see `.opencode/agents/`)

| Lane | Owns | May edit |
| --- | --- | --- |
| research | OSS/competitor/paper surveys | `docs/research.md` (read-only elsewhere) |
| architecture | requirements, OpenSpec, ADRs | `docs/architecture.md`, `docs/adr/`, `openspec/` |
| search | backends, ranking/dedup | `src/backend/`, `src/rank.rs` |
| performance | cache, transport, fan-out | `src/cache.rs`, `src/engine.rs`, `src/fetch.rs` |
| extraction | body extraction, token budget | `src/extract.rs` |
| security | threat model, guards, review | `docs/security.md`, `src/fetch.rs` (SSRF parts) |
| qa | tests, benchmarks, independent review | `tests/`, `benches/`, `docs/benchmark.md` |

Research/review agents are read-only by default.

## Commands

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo run --release -- bench            # offline perf/accuracy harness
cargo audit                             # if cargo-audit installed
```

## Targets (provisional, measured — see docs/performance.md)

Idle RSS ≤ 80 MB · working RSS ≤ 256 MB · cache-hit search P95 ≤ 20 ms ·
fast search P95 ≤ 2 s · default search output ≤ 1,500 tokens ·
≥ 50% token reduction vs raw-fetch baseline · nDCG@10 ≥ 95% of baseline ·
30 parallel agents · 24 h soak · ¥0 mandatory API cost.
