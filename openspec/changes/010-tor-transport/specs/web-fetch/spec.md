## ADDED Requirements

### Requirement: Tor transport opt-in and fail-closed

`tor_socks5h` SHALL accept only `socks5h://` loopback IP-literal (`socks5://` rejected: local DNS). Tor fetches SHALL use dedicated `Proxy::all` SOCKS5H clients (never direct, never env-proxy; separate semaphore 4), SHALL retain scheme/credential/literal-IP checks and manual redirects, and SHALL fail closed — unreachable Tor is an error, never a direct fallback. The tor setting SHALL join the policy fingerprint, segregating Tor cache entries from clearnet.

#### Scenario: Unreachable Tor never falls back to direct

- **WHEN** the configured SOCKS5H port is unreachable
- **THEN** the fetch SHALL error and SHALL NOT connect directly.
