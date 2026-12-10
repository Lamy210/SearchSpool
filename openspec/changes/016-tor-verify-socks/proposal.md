# Change 016: Tor success-path verification via fake SOCKS5H server

## Why

Change 010 proved fail-closed behaviour only; no test exercised a
successful SOCKS5H traversal (and no tor daemon exists in the dev
environment). A fake in-process SOCKS5 server proves: domain-form
CONNECT (no local DNS), relay to origin, robots via proxy, and cache
segregation on the success path.

## What changes

- Integration test with a minimal SOCKS5 server (records CONNECT
  targets, dials loopback at requested port, relays): web_fetch of
  http://example.test:<mockport>/page succeeds through the proxy and
  the CONNECT arrives as ATYP=3 domain form.
- Docs: requirements row upgraded from fail-closed-only to
  success-path-verified (fake proxy; live daemon still ⚠).

## Non-goals

Real tor daemon integration test (operator-side; documented).
