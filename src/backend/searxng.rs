use super::{retry_after_header, status_error, BackendError, BoxFut, SearchBackend};
use crate::model::SearchResult;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Per-engine circuit breaker states (ADR-0007).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineBreakerState {
    /// Normal operation: requests flow through.
    Closed,
    /// Engine is failing: requests are skipped, probe allowed after cooldown.
    Open,
    /// Cooldown expired: one probe request allowed to test recovery.
    HalfOpen,
}

/// Configuration for per-engine circuit breaker thresholds.
#[derive(Debug, Clone)]
pub struct EngineBreakerConfig {
    /// Consecutive failures before opening the circuit.
    pub failure_threshold: u32,
    /// Initial cooldown duration when circuit opens.
    pub initial_cooldown: Duration,
    /// Maximum cooldown duration (exponential backoff cap).
    pub max_cooldown: Duration,
    /// Backoff multiplier for consecutive open-cycle failures.
    pub backoff_multiplier: f64,
}

impl Default for EngineBreakerConfig {
    fn default() -> Self {
        Self {
            failure_threshold: 3,
            initial_cooldown: Duration::from_secs(5),
            max_cooldown: Duration::from_secs(60),
            backoff_multiplier: 2.0,
        }
    }
}

/// Per-engine circuit breaker state tracker.
#[derive(Debug, Clone)]
struct EngineBreaker {
    state: EngineBreakerState,
    consecutive_failures: u32,
    open_until: Option<Instant>,
    current_cooldown: Duration,
    /// Success count in closed state for reliability weighting.
    success_count: u64,
    /// Total request count for reliability weighting.
    total_count: u64,
}

impl EngineBreaker {
    fn new(config: &EngineBreakerConfig) -> Self {
        Self {
            state: EngineBreakerState::Closed,
            consecutive_failures: 0,
            open_until: None,
            current_cooldown: config.initial_cooldown,
            success_count: 0,
            total_count: 0,
        }
    }

    /// Check if a request to this engine should be allowed.
    fn allow_request(&mut self, now: Instant, _config: &EngineBreakerConfig) -> bool {
        match self.state {
            EngineBreakerState::Closed => true,
            EngineBreakerState::Open => {
                if let Some(until) = self.open_until {
                    if now >= until {
                        // Transition to half-open: allow one probe
                        self.state = EngineBreakerState::HalfOpen;
                        true
                    } else {
                        false
                    }
                } else {
                    // No cooldown set (shouldn't happen), treat as half-open
                    self.state = EngineBreakerState::HalfOpen;
                    true
                }
            }
            EngineBreakerState::HalfOpen => {
                // Only one probe allowed in half-open; subsequent calls denied
                // until the probe settles. For simplicity in this per-engine
                // tracker (no RAII guard needed since SearXNG reports outcomes
                // synchronously per response), we deny additional probes.
                false
            }
        }
    }

    /// Record a successful response from this engine.
    fn on_success(&mut self, config: &EngineBreakerConfig) {
        self.total_count += 1;
        self.success_count += 1;
        self.consecutive_failures = 0;
        self.current_cooldown = config.initial_cooldown;
        if self.state == EngineBreakerState::HalfOpen {
            self.state = EngineBreakerState::Closed;
        }
    }

    /// Record a failure (unresponsive/error) from this engine.
    fn on_failure(&mut self, now: Instant, config: &EngineBreakerConfig) {
        self.total_count += 1;
        self.consecutive_failures += 1;
        match self.state {
            EngineBreakerState::Closed => {
                if self.consecutive_failures >= config.failure_threshold {
                    self.state = EngineBreakerState::Open;
                    self.open_until = Some(now + self.current_cooldown);
                }
            }
            EngineBreakerState::HalfOpen => {
                // Probe failed: reopen with increased cooldown
                self.state = EngineBreakerState::Open;
                let next_cooldown = Duration::from_secs_f64(
                    self.current_cooldown.as_secs_f64() * config.backoff_multiplier,
                );
                self.current_cooldown = next_cooldown.min(config.max_cooldown);
                self.open_until = Some(now + self.current_cooldown);
            }
            EngineBreakerState::Open => {
                // Already open; extend cooldown if needed (shouldn't normally
                // receive failures while open, but defensive)
            }
        }
    }

    /// Compute reliability weight (0.0–1.0) for dynamic routing.
    fn reliability_weight(&self) -> f64 {
        if self.total_count == 0 {
            return 1.0; // No data: assume reliable
        }
        let base = self.success_count as f64 / self.total_count as f64;
        // Penalize open/half-open states
        match self.state {
            EngineBreakerState::Closed => base,
            EngineBreakerState::HalfOpen => base * 0.5,
            EngineBreakerState::Open => 0.0,
        }
    }
}

/// Upper bound on tracked engines. Engine names come from the instance
/// response (untrusted): a misbehaving or compromised upstream must not
/// grow the registry without limit. Real instances aggregate tens of
/// engines; past the cap, unseen names are simply not tracked.
const MAX_TRACKED_ENGINES: usize = 256;

/// Thread-safe per-engine circuit breaker registry.
#[derive(Debug)]
pub struct EngineBreakerRegistry {
    breakers: Mutex<HashMap<String, EngineBreaker>>,
    config: EngineBreakerConfig,
}

impl EngineBreakerRegistry {
    pub fn new(config: EngineBreakerConfig) -> Self {
        Self {
            breakers: Mutex::new(HashMap::new()),
            config,
        }
    }

    /// Check if an engine should receive a request.
    pub fn allow_engine(&self, engine: &str) -> bool {
        self.allow_engine_at(engine, Instant::now())
    }

    /// Record success for an engine.
    pub fn record_success(&self, engine: &str) {
        let mut map = self.breakers.lock().unwrap();
        if let Some(breaker) = Self::entry(&mut map, engine, &self.config) {
            breaker.on_success(&self.config);
        }
    }

    /// Record failure for an engine.
    pub fn record_failure(&self, engine: &str) {
        self.record_failure_at(engine, Instant::now());
    }

    /// Clock-injectable variant of [`Self::allow_engine`] so state-machine
    /// tests can drive time deterministically instead of sleeping (same
    /// pattern as `Engine::breaker_allow` in engine.rs).
    fn allow_engine_at(&self, engine: &str, now: Instant) -> bool {
        let mut map = self.breakers.lock().unwrap();
        match Self::entry(&mut map, engine, &self.config) {
            Some(breaker) => breaker.allow_request(now, &self.config),
            // Registry full and engine unknown: don't track, don't block.
            None => true,
        }
    }

    /// Clock-injectable variant of [`Self::record_failure`].
    fn record_failure_at(&self, engine: &str, now: Instant) {
        let mut map = self.breakers.lock().unwrap();
        if let Some(breaker) = Self::entry(&mut map, engine, &self.config) {
            breaker.on_failure(now, &self.config);
        }
    }

    /// Get-or-create a breaker, bounded by [`MAX_TRACKED_ENGINES`].
    fn entry<'m>(
        map: &'m mut HashMap<String, EngineBreaker>,
        engine: &str,
        config: &EngineBreakerConfig,
    ) -> Option<&'m mut EngineBreaker> {
        if !map.contains_key(engine) && map.len() >= MAX_TRACKED_ENGINES {
            return None;
        }
        Some(
            map.entry(engine.to_string())
                .or_insert_with(|| EngineBreaker::new(config)),
        )
    }

    /// Get reliability weights for all tracked engines.
    pub fn reliability_weights(&self) -> HashMap<String, f64> {
        let map = self.breakers.lock().unwrap();
        map.iter()
            .map(|(k, v)| (k.clone(), v.reliability_weight()))
            .collect()
    }

    /// Get snapshot of breaker states for observability.
    pub fn snapshots(&self) -> HashMap<String, EngineBreakerState> {
        let map = self.breakers.lock().unwrap();
        map.iter().map(|(k, v)| (k.clone(), v.state)).collect()
    }
}

#[derive(Debug, Deserialize)]
struct SearxngResponse {
    #[serde(default)]
    results: Vec<SearxngHit>,
    /// Per-engine error reports from SearXNG (e.g., [["duckduckgo", "CAPTCHA"]]).
    #[serde(default)]
    unresponsive_engines: Vec<Vec<String>>,
}
#[derive(Debug, Deserialize)]
struct SearxngHit {
    url: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    content: String,
    #[serde(default, rename = "publishedDate", alias = "published_date")]
    published_date: Option<String>,
    /// The primary engine that produced this hit (e.g., "google cse", "brave").
    #[serde(default)]
    engine: Option<String>,
    /// All engines that contributed to this hit. Parsed for future
    /// per-engine circuit breaker / routing weight work; currently unused.
    #[serde(default)]
    #[allow(dead_code)]
    engines: Vec<String>,
}

pub struct SearXngBackend {
    client: reqwest::Client,
    base_url: String,
    name: String,
    /// Per-engine circuit breakers (ADR-0007). In-process only; resets on
    /// restart, like the per-backend breakers in engine.rs (ADR-0014).
    breakers: EngineBreakerRegistry,
}

impl SearXngBackend {
    pub fn new(client: reqwest::Client, base_url: String) -> Self {
        Self::with_breaker_config(client, base_url, EngineBreakerConfig::default())
    }

    /// Construct with explicit per-engine breaker thresholds/timeouts.
    pub fn with_breaker_config(
        client: reqwest::Client,
        base_url: String,
        config: EngineBreakerConfig,
    ) -> Self {
        // Backend NAME is shown in cache_stats/logs: never embed URL
        // userinfo credentials in it. The request URL itself keeps the
        // operator-configured value (host-side config only).
        let display = match url::Url::parse(&base_url) {
            Ok(mut u) => {
                let _ = u.set_username("");
                let _ = u.set_password(None);
                u.to_string().trim_end_matches('/').to_string()
            }
            Err(_) => "searxng".to_string(),
        };
        Self {
            name: format!("searxng:{display}"),
            client,
            base_url: base_url.trim_end_matches('/').to_string(),
            breakers: EngineBreakerRegistry::new(config),
        }
    }

    /// Reliability weights per engine, for routing/observability.
    pub fn engine_weights(&self) -> HashMap<String, f64> {
        self.breakers.reliability_weights()
    }

    /// Breaker state snapshot per engine, for observability.
    pub fn engine_states(&self) -> HashMap<String, EngineBreakerState> {
        self.breakers.snapshots()
    }
}

/// Normalize an upstream engine name into a stable breaker key. Engine
/// names come from the instance response (untrusted): keep them bounded
/// and free of separators so the registry cannot be flooded with keys
/// that differ only by whitespace/case, or collide with source prefixes.
fn engine_key(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let key: String = trimmed
        .chars()
        .take(64)
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    if key.chars().all(|c| c == '-') {
        None
    } else {
        Some(key)
    }
}

/// Some engines (brave) emit instance-relative redirector links
/// (`http:///go/v1/...` with an empty host, or `/go/...`). Resolve them
/// against the configured instance base so agents get a usable URL
/// (the instance 302s to the real target, which web_fetch follows).
fn absolutize(base: &str, url: &str) -> String {
    let base_url = format!("{}/", base.trim_end_matches('/'));
    let Ok(b) = url::Url::parse(&base_url) else {
        return url.to_string();
    };
    // Determine the instance-relative reference (path + query) to join.
    let rel: Option<String> = if url.starts_with("http:///") || url.starts_with("https:///") {
        // Empty-host redirector link: take from the first "/go/" (or the
        // first path slash after the authority slashes).
        url.find("/go/")
            .map(|pos| url[pos..].to_string())
            .or_else(|| url.find(":///").map(|pos| url[pos + 3..].to_string()))
    } else if let Ok(u) = url::Url::parse(url) {
        if u.host_str().map(|h| !h.is_empty()).unwrap_or(false) {
            return url.to_string();
        }
        Some(match u.query() {
            Some(q) => format!("{}?{q}", u.path()),
            None => u.path().to_string(),
        })
    } else if url.starts_with('/') {
        Some(url.to_string())
    } else {
        None
    };
    match rel {
        // Relative join preserves any instance subpath prefix in `b`.
        Some(r) => b
            .join(r.trim_start_matches('/'))
            .map(|j| j.to_string())
            .unwrap_or_else(|_| url.to_string()),
        None => url.to_string(),
    }
}

impl SearchBackend for SearXngBackend {
    fn name(&self) -> &str {
        &self.name
    }
    fn search<'a>(
        &'a self,
        query: &'a str,
        count: usize,
        lang: &'a str,
    ) -> BoxFut<'a, Result<Vec<SearchResult>, BackendError>> {
        Box::pin(async move {
            let mut req = self
                .client
                .get(format!("{}/search", self.base_url))
                .query(&[("q", query), ("format", "json"), ("pageno", "1")])
                .header(reqwest::header::ACCEPT, "application/json");
            if !lang.is_empty() {
                req = req.query(&[("language", lang)]);
            }
            let resp = req.send().await.map_err(|e| super::map_reqwest_err(&e))?;
            let status = resp.status();
            if status == reqwest::StatusCode::FORBIDDEN {
                // SearXNG returns 403 when format=json is not enabled.
                return Err(BackendError::DisabledFormat);
            }
            if status == reqwest::StatusCode::UNAUTHORIZED {
                return Err(BackendError::Auth);
            }
            if !status.is_success() {
                let ra = retry_after_header(&resp);
                return Err(status_error(status, ra.as_deref()));
            }
            let bytes = super::read_capped(resp, 1_000_000).await?;
            let parsed: SearxngResponse = serde_json::from_slice(&bytes)
                .map_err(|e| BackendError::Parse(format!("searxng json: {e}")))?;
            // Record per-engine failures from unresponsive_engines (ADR-0007).
            let unresponsive: Vec<String> = parsed
                .unresponsive_engines
                .iter()
                .filter_map(|v| v.first().cloned())
                .collect();
            if !unresponsive.is_empty() {
                tracing::warn!(
                    backend = %self.name,
                    engines = ?unresponsive,
                    "SearXNG reported unresponsive engines"
                );
                for raw in &unresponsive {
                    if let Some(key) = engine_key(raw) {
                        self.breakers.record_failure(&key);
                    }
                }
            }

            // Snapshot reliability weights ONCE per response: taking the
            // registry lock per hit would be O(n²) map clones under load.
            let weights = self.breakers.reliability_weights();

            // Collect results with engine keys for success recording and weight sorting.
            let mut weighted_results: Vec<(f64, SearchResult)> = parsed
                .results
                .into_iter()
                .filter(|h| !h.url.is_empty())
                .map(|h| {
                    let url = absolutize(&self.base_url, &h.url);
                    // Engine-level attribution: "searxng:<engine>" when available,
                    // falling back to plain "searxng" for backward compatibility.
                    // Sanitize the engine name to prevent source-field injection.
                    let (source, ekey) = match &h.engine {
                        Some(eng) if !eng.trim().is_empty() => {
                            let sanitized: String = eng
                                .chars()
                                .map(|c| {
                                    if c.is_alphanumeric() || c == '-' || c == '_' {
                                        c
                                    } else {
                                        '-'
                                    }
                                })
                                .collect();
                            let key = engine_key(eng);
                            (format!("searxng:{sanitized}"), key)
                        }
                        _ => ("searxng".to_string(), None),
                    };
                    // Record success for the engine that produced this hit.
                    if let Some(ref k) = ekey {
                        self.breakers.record_success(k);
                    }
                    // Reliability weight from the pre-response snapshot:
                    // this hit's own success is counted for future requests,
                    // not retroactively for its own ordering.
                    let weight = ekey
                        .as_ref()
                        .and_then(|k| weights.get(k).copied())
                        .unwrap_or(1.0);
                    let mut r = SearchResult::new(url, h.title, h.content, source);
                    r.published = h.published_date;
                    (weight, r)
                })
                .collect();

            // Sort by reliability weight descending: more reliable engines first.
            // Stable sort preserves original order within equal weights.
            weighted_results
                .sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

            let mut out: Vec<SearchResult> = weighted_results.into_iter().map(|(_, r)| r).collect();
            out.truncate(count.max(1));
            if out.is_empty() {
                return Err(BackendError::Empty);
            }
            Ok(out)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn absolutizes_relative_go_links() {
        assert_eq!(
            absolutize("http://127.0.0.1:18888", "http:///go/v1/abc"),
            "http://127.0.0.1:18888/go/v1/abc"
        );
        assert_eq!(
            absolutize("http://127.0.0.1:18888/", "/go/v1/xyz"),
            "http://127.0.0.1:18888/go/v1/xyz"
        );
        assert_eq!(
            absolutize("http://127.0.0.1:18888", "https://tokio.rs/docs"),
            "https://tokio.rs/docs"
        );
        // Instance subpath prefix is preserved; query survives the join.
        assert_eq!(
            absolutize("http://127.0.0.1:18888/searxng", "http:///go/v1/abc?x=1"),
            "http://127.0.0.1:18888/searxng/go/v1/abc?x=1"
        );
    }

    #[test]
    fn parses_searxng_shape() {
        let v: SearxngResponse = serde_json::from_str(r#"{"results":[{"url":"https://example.com/a","title":"A","content":"snip","publishedDate":"2026-01-01"}]}"#).unwrap();
        assert_eq!(v.results.len(), 1);
        assert_eq!(v.results[0].published_date.as_deref(), Some("2026-01-01"));
        assert!(v.results[0].engine.is_none());
    }

    #[test]
    fn parses_searxng_engine_attribution() {
        let json = r#"{
            "results": [
                {"url":"https://example.com/a","title":"A","content":"snip","engine":"google cse","engines":["google cse"]},
                {"url":"https://example.com/b","title":"B","content":"snip2","engine":"brave","engines":["brave","duckduckgo"]}
            ],
            "unresponsive_engines": [["duckduckgo", "CAPTCHA"]]
        }"#;
        let v: SearxngResponse = serde_json::from_str(json).unwrap();
        assert_eq!(v.results.len(), 2);
        assert_eq!(v.results[0].engine.as_deref(), Some("google cse"));
        assert_eq!(v.results[0].engines, vec!["google cse"]);
        assert_eq!(v.results[1].engine.as_deref(), Some("brave"));
        assert_eq!(v.results[1].engines, vec!["brave", "duckduckgo"]);
        assert_eq!(v.unresponsive_engines.len(), 1);
        assert_eq!(v.unresponsive_engines[0], vec!["duckduckgo", "CAPTCHA"]);
    }

    #[test]
    fn engine_key_normalizes_and_bounds() {
        // Basic normalization: lowercase, alphanumeric/dash/underscore only.
        assert_eq!(engine_key("Google CSE"), Some("google-cse".to_string()));
        assert_eq!(engine_key("brave"), Some("brave".to_string()));
        assert_eq!(engine_key("DuckDuckGo!"), Some("duckduckgo-".to_string()));
        // Empty or whitespace-only returns None.
        assert_eq!(engine_key(""), None);
        assert_eq!(engine_key("   "), None);
        // All-non-alnum becomes all dashes → None.
        assert_eq!(engine_key("!!!"), None);
        // Bounded to 64 chars.
        let long = "a".repeat(100);
        assert_eq!(engine_key(&long).unwrap().len(), 64);
    }

    #[test]
    fn breaker_closed_to_open_after_threshold() {
        let config = EngineBreakerConfig {
            failure_threshold: 3,
            initial_cooldown: Duration::from_secs(5),
            max_cooldown: Duration::from_secs(60),
            backoff_multiplier: 2.0,
        };
        let registry = EngineBreakerRegistry::new(config);
        let engine = "test-engine";

        // First two failures: still closed (allowed).
        assert!(registry.allow_engine(engine));
        registry.record_failure(engine);
        assert!(registry.allow_engine(engine));
        registry.record_failure(engine);
        assert!(registry.allow_engine(engine));

        // Third failure trips the breaker to open.
        registry.record_failure(engine);
        assert!(!registry.allow_engine(engine));
        assert_eq!(
            *registry.snapshots().get(engine).unwrap(),
            EngineBreakerState::Open
        );
    }

    #[test]
    fn breaker_half_open_probe_success_closes() {
        let config = EngineBreakerConfig {
            failure_threshold: 1,
            initial_cooldown: Duration::from_secs(5),
            max_cooldown: Duration::from_secs(60),
            backoff_multiplier: 2.0,
        };
        let registry = EngineBreakerRegistry::new(config);
        let engine = "probe-engine";
        let t0 = Instant::now();

        // Trip the breaker at t0.
        registry.record_failure_at(engine, t0);
        assert!(!registry.allow_engine_at(engine, t0));

        // Before cooldown expires: still open.
        assert!(!registry.allow_engine_at(engine, t0 + Duration::from_secs(4)));

        // After cooldown expires → half-open probe allowed.
        let t1 = t0 + Duration::from_secs(5);
        assert!(registry.allow_engine_at(engine, t1));
        assert_eq!(
            *registry.snapshots().get(engine).unwrap(),
            EngineBreakerState::HalfOpen
        );

        // Second call while half-open is denied (only one probe).
        assert!(!registry.allow_engine_at(engine, t1));

        // Probe succeeds → closes.
        registry.record_success(engine);
        assert!(registry.allow_engine_at(engine, t1));
        assert_eq!(
            *registry.snapshots().get(engine).unwrap(),
            EngineBreakerState::Closed
        );
    }

    #[test]
    fn breaker_half_open_probe_failure_reopens_with_backoff() {
        let config = EngineBreakerConfig {
            failure_threshold: 1,
            initial_cooldown: Duration::from_secs(5),
            max_cooldown: Duration::from_secs(60),
            backoff_multiplier: 2.0,
        };
        let registry = EngineBreakerRegistry::new(config);
        let engine = "backoff-engine";
        let t0 = Instant::now();

        // Trip the breaker at t0 → open until t0+5s.
        registry.record_failure_at(engine, t0);
        assert!(!registry.allow_engine_at(engine, t0));

        // Cooldown expires → half-open probe.
        let t1 = t0 + Duration::from_secs(5);
        assert!(registry.allow_engine_at(engine, t1));

        // Probe fails at t1 → reopens with doubled cooldown (10s from t1).
        registry.record_failure_at(engine, t1);
        assert!(!registry.allow_engine_at(engine, t1));
        assert_eq!(
            *registry.snapshots().get(engine).unwrap(),
            EngineBreakerState::Open
        );

        // At t1+5s (the original cooldown): should NOT be available — new
        // cooldown is 10s.
        assert!(!registry.allow_engine_at(engine, t1 + Duration::from_secs(5)));

        // At t1+9s: still within 10s cooldown.
        assert!(!registry.allow_engine_at(engine, t1 + Duration::from_secs(9)));

        // At t1+10s: doubled cooldown expired → half-open again.
        let t2 = t1 + Duration::from_secs(10);
        assert!(registry.allow_engine_at(engine, t2));
        assert_eq!(
            *registry.snapshots().get(engine).unwrap(),
            EngineBreakerState::HalfOpen
        );
    }

    #[test]
    fn reliability_weight_reflects_success_rate_and_state() {
        let config = EngineBreakerConfig::default();
        let registry = EngineBreakerRegistry::new(config);
        let engine = "weight-engine";

        // No data: weight = 1.0.
        let weights = registry.reliability_weights();
        // Engine not tracked yet → not in map; search code defaults to 1.0.
        assert!(!weights.contains_key(engine));

        // Record 3 successes, 1 failure → 75% success rate.
        registry.record_success(engine);
        registry.record_success(engine);
        registry.record_success(engine);
        registry.record_failure(engine);
        let w = registry.reliability_weights().get(engine).copied().unwrap();
        assert!((w - 0.75).abs() < f64::EPSILON);

        // Trip the breaker → weight drops to 0.0.
        registry.record_failure(engine);
        registry.record_failure(engine);
        let w = registry.reliability_weights().get(engine).copied().unwrap();
        assert!((w - 0.0).abs() < f64::EPSILON);
    }
}
