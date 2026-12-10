# Tasks — 010 Tor transport

- [x] ADR-0015 (external tor SOCKS5H decision, threat model, DNS-leak analysis)
- [x] Config: tor_socks5h parse/validate (socks5h + loopback only), env, Debug redaction n/a (addr printed? keep hidden), fingerprint inclusion
- [x] Fetcher Tor mode: Proxy::all clients, no resolve/pin, separate semaphore, fail-closed; redirect rules retained
- [x] Doctor row for tor validity
- [x] Tests: config validation (socks5 rejected), fail-closed (closed socks port + reachable mock => error, never direct), cache segregation via fingerprint, literal-private refusal in tor mode
- [x] Docs: security.md Tor row, README opt-in section, requirements rows
- [x] Independent review round
