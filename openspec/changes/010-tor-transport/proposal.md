# Change 010: Tor transport (opt-in, fail-closed, segregated)

## Why

Some lawful public information is only reachable via Tor/onion
services. SearchSpool must support it without ever weakening the
default clearnet posture: off by default, explicit operator opt-in
via a local external tor daemon (SOCKS5H), fail-closed, fully
segregated cache/transport from clearnet.

## What changes

- Config `tor_socks5h` (`SEARCHSPOOL_TOR_SOCKS5H=socks5h://127.0.0.1:<port>`):
  strict validation (socks5h scheme only — `socks5://` resolves DNS
  locally and is rejected; loopback IP-literal host only).
- Fetcher Tor mode: dedicated SOCKS5H clients via `Proxy::all`
  (never direct, never env-proxy), separate semaphore (4), manual
  redirect loop with per-hop URL validation retained; local DNS
  resolution/pinning skipped by design in Tor mode (remote
  resolution is the point; literal-IP/credential/scheme checks
  retained). No direct fallback, ever: unreachable Tor = error.
- Cache segregation: tor setting joins the policy fingerprint, so
  Tor-fetched pages/searches can never be served on the clearnet
  path (and vice versa) — existing fingerprint machinery.
- Doctor reports Tor configuration validity.
- ADR-0015 records the external-tor-first decision (arti-client
  rejected for now: MSRV 1.92 > 1.89, pre-1.0 churn, exit(1) risk;
  embedded C tor deferred: supervision/size).

## Non-goals

Automated onion search engines (Ahmia ToS prohibits scraping without
permission — user-initiated onion fetches via web_fetch only);
using Tor to evade third-party rate limits/CAPTCHAs; bundling tor.
