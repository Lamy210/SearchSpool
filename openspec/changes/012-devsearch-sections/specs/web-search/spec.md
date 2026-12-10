## ADDED Requirements

### Requirement: Version-aware pkg-docs in docs arm

A planner strong-version in the query SHALL add versioned doc links (docs.rs/{crate}/{ver}, npmjs version page, PyPI versioned metadata, hexdocs {pkg}/{ver}/), and `pkg-docs` SHALL join the Docs deep arm in addition to Packages.

#### Scenario: Versioned docs link emitted

- **WHEN** a docs query names a package plus a strong version
- **THEN** versioned official doc links SHALL be emitted even when web engines return nothing.
