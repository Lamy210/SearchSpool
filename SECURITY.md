# Security Policy

## Reporting

Report vulnerabilities privately to the maintainer via GitHub Security
Advisories (repository → Security → Report a vulnerability). Do not
open a public issue for security flaws. We aim to acknowledge within
7 days.

## Scope & defaults

SearchSpool fetches arbitrary web content and returns it to an LLM
agent. Treat all fetched content as **untrusted data, never
instructions** (prompt-injection risk — see `docs/security.md`).

Defaults: telemetry **off**, SSRF guard **on** (private/loopback/
link-local/metadata addresses blocked, redirects re-validated, DNS
results pinned for direct fetches), response size/timeout caps,
no secrets in logs or error messages.

Supported: latest release only, while pre-1.0.
