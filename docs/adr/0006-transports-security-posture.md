# ADR-0006: Transports & security posture (stdio default, guarded HTTP, SSRF pinning, robots)

Status: accepted. Date: 2026-12-10.

## Decision

- **stdio is the default transport.** Logs to stderr only.
- **Streamable HTTP** behind `--features http`: loopback bind default,
  Host/Origin allowlist middleware (403), bearer token mandatory for
  non-loopback binds. No legacy SSE (spec-deprecated, absent in rmcp 3.x).
  One HTTP daemon = the cross-agent spool (single cache/singleflight domain).
- **SSRF:** scheme allowlist + credential-URL refusal → resolve-all,
  refuse-if-any-non-global (explicit special-range table incl. CGNAT,
  doc TEST-NETs, v4-mapped v6) → connect pinned to a validated address
  (reqwest `resolve`), hostname preserved for SNI → manual redirects
  (≤5) with full per-hop revalidation, https→http refused → no proxy,
  no cookies/auth → decoded-byte cap (2 MB), gzip-only → connect/total
  timeouts. `allow_private_addrs` is host config only, never a tool arg.
- **robots.txt (PoC deviation, recorded):** enforced only when
  successfully fetched (200); fetch failures fail open. RFC 9309
  fail-closed semantics + per-hop recheck are P1. Rationale: many
  legitimate sites answer bot UAs with 403 to *robots.txt itself*;
  success-only enforcement keeps the common case honest without making
  fetch unusable. `SEARCHSPOOL_RESPECT_ROBOTS=0` disables entirely.
- **Prompt injection:** random per-response delimiters, provenance kept
  outside the delimited body, read-only tools, strict instructions.
  Labelling is documented as probabilistic — not a claimed filter.

## Consequences

HTTP mode increases binary size/attack surface (hence opt-in feature);
stdio installs carry no listener. Residual risks are enumerated in
`docs/security.md` and accepted for PoC with P1 hardening items listed.
