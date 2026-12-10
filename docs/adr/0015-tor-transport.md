# ADR-0015: Tor transport via external SOCKS5H (opt-in, fail-closed)

Status: accepted. Date: 2026-12-10.

## Context

Some lawful public information lives on Tor/onion services. The
constraint set (single binary, MSRV 1.89, minimal deps, no bundled
daemons) rules out the alternatives reviewed in docs/research.md:
arti-client 0.49 needs rustc 1.92, is pre-1.0 with possible
`exit(1)` on obsolete consensus, and pulls ~40 direct deps; embedded
C tor means per-arch bundles + supervision + update responsibility.

## Decision

- **External tor daemon + SOCKS5H only**, enabled solely by
  `SEARCHSPOOL_TOR_SOCKS5H=socks5h://127.0.0.1:<port>` (loopback
  IP-literal, explicit port). `socks5://` is rejected: it resolves
  DNS locally (leaks target hostnames, breaks .onion).
- **Fail-closed**: invalid config refuses every fetch; unreachable
  tor is a fetch error. There is no code path from Tor mode to a
  direct connection (`Proxy::all`, never `.no_proxy()`, separate
  client cache and semaphore).
- **No local DNS in Tor mode**: resolve-and-pin is skipped by design
  (remote resolution is the feature); scheme/credential/length and
  literal-IP validation, redirect-loop revalidation, robots, size
  caps and deadlines all still apply. Resolved-IP SSRF pinning is
  impossible through a proxy and is not claimed.
- **Segregation**: the tor setting joins the policy fingerprint, so
  Tor-fetched pages/searches can never be served on the clearnet
  path and vice versa. Search backends (plain reqwest clients) are
  unaffected — Tor mode governs the SSRF-guarded fetcher
  (`web_fetch`, robots, docs discovery fetches).
- **No automated onion search**: Ahmia's terms prohibit scraping
  without permission; onion access is user-initiated `web_fetch` of
  specific URLs the operator/agent chose. Tor is never used to evade
  third-party rate limits or bot controls.

## Consequences

Operators must run and supervise their own tor daemon; first-circuit
latency is borne by fetch timeouts. Revisit arti-client when MSRV
rises or its API stabilizes (re-evaluate deps/size then).
