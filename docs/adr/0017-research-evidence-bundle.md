# ADR-0017: Research Session Evidence Bundle Format

Status: accepted. Date: 2026-12-30. Refines ADR-0009.

## Context

Design.md (ADR-0009 section) states: "Research Sessionは一時ディレクトリにエビデンスバンドルとして保存。"
However, no structured format existed — Research mode returned the same plain-text
`SearchOutput` as other modes, with no machine-readable provenance capture.

Agents running research sessions need auditable, shareable evidence records that
preserve the full provenance chain: which backends contributed, what content hashes
were observed, and when the search occurred.

## Decision

- **`EvidenceBundle` struct** (`src/evidence.rs`): versioned (v1) JSON-serializable
  container holding query, ISO-8601 timestamp, mode, ranked `EvidenceItem`s (url,
  title, snippet, source backend, published date, content_hash), backend trace,
  token estimate, and cache-hit flag.
- **Automatic persistence**: `Engine::maybe_save_evidence()` fires only when
  `mode == Mode::Research`, after both the single-query and fused multi-subquery
  return paths. Failures log a WARN and never block the search response.
- **Storage location**: `<temp_dir>/searchspool-evidence/<timestamp>-<slug>.json`.
  Filename uses sanitized query slug (alphanumeric + hyphens, max 60 chars) for
  human readability and filesystem safety.
- **No API surface change**: the MCP tool continues returning `SearchOutput.text`.
  The bundle is a side-effect artifact for agent consumption, not a user-facing
  response format.

## Consequences

- Research sessions now produce durable, auditable evidence files automatically.
- No performance impact on non-Research modes (early return on mode check).
- Temp directory cleanup is the operator's responsibility; bundles are small (JSON).
- Forward compatibility via `version: u32` field.
