## ADDED Requirements

### Requirement: Tor success-path traversal

A fetch through SOCKS5H SHALL send a domain-form CONNECT (ATYP=3, no local DNS resolution), SHALL relay to the origin, SHALL apply robots checks via the proxy, and SHALL keep cache segregation on the success path.

#### Scenario: Domain-form CONNECT reaches origin via proxy

- **WHEN** web_fetch targets a host through a SOCKS5H proxy
- **THEN** CONNECT SHALL arrive in domain form and the page SHALL be returned through the relay.
