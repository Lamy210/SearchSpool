# ADR-0015: Per-engine circuit breaker within SearXNG

Status: accepted. Date: 2026-12-24. Extends ADR-0007 (backend-level ordering) and ADR-0002 (backend chain).

## Context

SearXNG is a meta-search engine that aggregates results from dozens of
upstream engines (Google, Brave, DuckDuckGo, etc.). When an upstream engine
is unresponsive, SearXNG reports it in the `unresponsive_engines` field of
its JSON response. Prior to this decision, SearchSpool treated the entire
SearXNG instance as a single unit: if the instance responded, all its
engines were considered healthy. This meant that a single flaky upstream
(e.g., DuckDuckGo CAPTCHA storms) would degrade result quality on every
request without any adaptive response.

The backend-level circuit breaker (ADR-0007) operates at the granularity
of whole backends (e.g., "searxng:http://instance-a"). It cannot distinguish
between individual upstream engines within a SearXNG instance. A finer-
grained mechanism is needed to skip known-bad engines and weight results
by per-engine reliability.

## Decision

1.  **Per-engine circuit breaker registry.** Each `SearXngBackend` instance
    owns an `EngineBreakerRegistry` (`src/backend/searxng.rs`) that tracks
    circuit breaker state independently for each upstream engine name
    reported by the instance. The registry is bounded to 256 tracked
    engines (`MAX_TRACKED_ENGINES`) to prevent untrusted upstream responses
    from growing memory without limit.

2.  **Three-state machine (Closed → Open → HalfOpen).** Identical semantics
    to the backend-level breaker:
    -   **Closed:** requests flow normally. Consecutive failures counted.
    -   **Open:** engine is skipped entirely. After `initial_cooldown`
        (default 5s), transitions to HalfOpen.
    -   **HalfOpen:** exactly one probe request allowed. Success → Closed;
        failure → Open with exponentially increased cooldown (multiplier
        2.0, capped at `max_cooldown` = 60s).

3.  **Failure signal from `unresponsive_engines`.** When SearXNG returns
    `unresponsive_engines: [["duckduckgo", "CAPTCHA"], ...]`, each named
    engine records a failure in the registry. Engine names are normalized
    via `engine_key()`: lowercased, non-alphanumeric replaced with dashes,
    truncated to 64 characters, empty/all-dash keys rejected.

4.  **Success signal from result attribution.** Each search result carries
    an `engine` field (the primary engine that produced it). On successful
    response parsing, every hit's engine records a success. Results are
    sorted by reliability weight (descending) before truncation, so hits
    from more reliable engines appear first.

5.  **Reliability weight for routing.** Each breaker computes a weight
    (0.0–1.0) based on success rate and current state: Closed uses raw
    success ratio, HalfOpen halves it, Open returns 0.0. Untracked engines
    default to 1.0 (optimistic). This weight is used for intra-response
    result sorting; cross-backend routing integration is deferred.

6.  **In-process only.** Like the backend-level breakers (ADR-0007), state
    resets on process restart. Acceptable for a single-binary tool.

## Configuration defaults

| Parameter            | Default |
|----------------------|---------|
| `failure_threshold`  | 3       |
| `initial_cooldown`   | 5s      |
| `max_cooldown`       | 60s     |
| `backoff_multiplier` | 2.0     |
| `MAX_TRACKED_ENGINES`| 256     |

Configurable via `EngineBreakerConfig`; constructor accepts custom config.

## Consequences

-   Flaky upstream engines are automatically suppressed after repeated
    failures, improving result quality without operator intervention.
-   Recovery is automatic: half-open probes test readiness with exponential
    backoff, preventing thundering herd on recovering engines.
-   Result ordering favors reliable engines within a SearXNG response,
    improving relevance without external re-ranking.
-   Memory is bounded: rogue instances cannot flood the registry with
    arbitrary engine names.
-   Engine names are untrusted input: normalization prevents injection
    into source fields and key collisions.
-   Cross-backend dynamic routing (using weights to select between multiple
    SearXNG instances or between SearXNG and Brave/Tavily) is NOT yet
    implemented. Weights are computed and exposed via `engine_weights()`
    for future integration.

## Related

-   ADR-0007 (engine concurrency/deadlines): backend-level ordering and
    EWMA tracking. This decision adds a finer granularity within SearXNG.
-   ADR-0002 (backend chain): SearXNG is the primary backend; per-engine
    reliability improves its effective quality.
-   ADR-0014 (stale-if-error): complementary availability strategy at the
    fetch layer; this decision operates at the search aggregation layer.

## Implementation notes

-   `EngineBreakerRegistry` uses `Mutex<HashMap>` for thread safety.
    Lock is held briefly per operation; no RAII guard needed because
    SearXNG reports outcomes synchronously per response.
-   Reliability weights are snapshotted ONCE per response to avoid O(n²)
    map clones under load.
-   `engine_key()` rejects all-dash keys to prevent empty-name collisions.
-   Source field attribution uses sanitized engine name (`searxng:<engine>`)
    to prevent injection; falls back to plain `searxng` when attribution
    is unavailable.
-   Unit tests cover: closed→open threshold, half-open probe success/failure,
    exponential backoff, reliability weight computation, key normalization.

## Changelog

-   2026-12-24: Initial version. Documents implementation already present
    in `src/backend/searxng.rs` since searchspool-enhancement-roadmap P0.
