## ADDED Requirements

### Requirement: Native hybrid retrieval
The system SHALL provide opt-in local lexical and semantic retrieval without requiring Semble, QMD, paid APIs or GPU.
#### Scenario: Natural-language code query
- **WHEN** an authorized workspace is indexed and a natural-language query is submitted
- **THEN** results include ranked relevant chunks with source revision and exact locations within the requested token budget.
#### Scenario: Model unavailable
- **WHEN** local inference cannot run
- **THEN** lexical retrieval remains available with an explicit degraded status and no external inference fallback.

### Requirement: Workspace and revision isolation
The system SHALL enforce registered roots, current authorization, revision filters and transport policies across indexes and references.
#### Scenario: Unauthorized source
- **WHEN** a query or context reference targets an unauthorized or revoked workspace
- **THEN** no content, snippet or sensitive metadata is returned.
#### Scenario: Historical version
- **WHEN** a revision is requested
- **THEN** results are restricted to that revision or report unavailable.

### Requirement: Incremental consistent indexes
The system SHALL publish complete index generations atomically and invalidate deleted or changed content.
#### Scenario: Interrupted indexing
- **WHEN** a process stops during generation construction
- **THEN** incomplete generations are not searchable and recovery preserves the last valid authorized generation.

### Requirement: Structured multi-source evidence
The system SHALL support code, documents, Git history, cached web content and supported PDF/Office formats with source coordinates.
#### Scenario: Unsupported document
- **WHEN** a document cannot be parsed within limits
- **THEN** ingestion reports the failure without fabricating text or blocking unrelated sources.

### Requirement: Bounded context
The system SHALL return compact untrusted evidence and scoped references for further reading.
#### Scenario: Large output
- **WHEN** evidence exceeds the token budget
- **THEN** the response is bounded and indicates truncation and authorized continuation.
#### Scenario: Imported test failure
- **WHEN** a test log is compressed
- **THEN** failure evidence and exit status are preserved.

### Requirement: Existing web compatibility
The system SHALL preserve existing default build and web tool behavior.
#### Scenario: Web-only installation
- **WHEN** local retrieval features are disabled
- **THEN** no model is required or loaded and existing web tools remain available.