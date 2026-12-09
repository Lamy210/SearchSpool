# Contributing

See `AGENTS.md` for development rules and lane ownership.

1. OpenSpec change or ADR first for behaviour/architecture changes.
2. `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test` green.
3. Benchmarks: same-condition before/after; failures count; report
   accuracy alongside speed (`docs/benchmark.md`).
4. New dependencies: justify in PR (maintenance, license, binary-size
   impact); `cargo audit` clean.
5. Docs (EN primary, JA mirror where noted in `docs/`) updated in the
   same PR.
