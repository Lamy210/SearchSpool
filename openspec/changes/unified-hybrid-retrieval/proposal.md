# Unified hybrid retrieval

## Why
SearchSpool currently provides compact web search and SQLite FTS5 local documentation helpers. Agents still need separate code search and repeated file reads. Provide native high-precision retrieval without requiring Semble, QMD, Python, GPU or paid APIs.

## Scope
Code, Markdown/OpenSpec, configuration, Git history/diffs, multiple repositories, cached web pages, PDF and Office. Hybrid lexical, semantic and structural retrieval, optional reranking, evidence references and bounded context output. Existing web tools and default build remain compatible.

## Relationship to existing work
Extends searchspool-enhancement-roadmap P1 local docs and P2 hybrid/reranking tasks; do not implement duplicate pipelines. ADR-0008 and local_docs remain compatible. Existing Tor, budget and SearXNG work is a separate lane; this change does not alter network routing.

## Non-goals
Training foundation models, writing a new vector database, unrestricted filesystem access, arbitrary MCP shell execution, mandatory remote inference.

## Impact
Optional Cargo features, local index storage, new read-only MCP tools and CLI administration. All dependencies and performance targets require verification before implementation promotion. This PR is design only.