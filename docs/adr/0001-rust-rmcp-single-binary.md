# ADR-0001: Rust + rmcp, single binary, stdio-first

Status: accepted (PoC). Date: 2026-12-10.

## Context

Constraints: idle RSS ≤ 80 MB, no runtime prerequisite (macOS ARM64,
Linux x86_64), distribution as one pinned artifact, CPU-light JSON-RPC
around network-bound work, Japanese full-text roadmap (Lindera exists
only in the Rust ecosystem among surveyed options).

## Decision

Rust (MSRV 1.88) with official `rmcp` 3.13 pinned, feature-minimal
(`server, macros, transport-io, base64`; no default `chrono` per
upstream RUSTSEC-2026-0543 note). reqwest 0.13 + rustls. Extraction and
indexing in-process; no Node/Python subprocesses, no floating
`npx @latest` installs.

## Alternatives considered

Go (official SDK): equal extraction F1 in shared bench, simpler HTTP,
calmer SDK line; loses the Lindera path and has a higher GC RSS floor.
TS/Python: SDK popularity, but runtime + RSS + floating-install
distribution contradict the product. Revisit only on measured Rust pain
(compile time/binary size), per `docs/research.md`.

## Consequences

Fast-moving rmcp 3.x minors → pin exact versions, expect churn, run
conformance smoke tests per bump. Weekly-minor breakage risk is accepted
and mitigated by the lockfile + audit CI.
