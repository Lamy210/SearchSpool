//! Runtime observability: counters and snapshots for cache, singleflight,
//! backends, HTTP pool, tokens and process RSS.
//!
//! Privacy: metrics are counts, durations and sizes only — never queries,
//! URLs, headers, or secret values. Backend names are the credential-
//! redacted display names already used in traces.

use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Default)]
pub struct EngineMetrics {
    pub searches: AtomicU64,
    pub search_cache_hits: AtomicU64,
    pub fetches: AtomicU64,
    pub fetch_cache_hits: AtomicU64,
    pub rate_limited: AtomicU64,
    pub tokens_search_out: AtomicU64,
    pub tokens_fetch_out: AtomicU64,
    pub tokens_fetch_total: AtomicU64,
}

impl EngineMetrics {
    pub fn snapshot(&self) -> EngineMetricsSnapshot {
        EngineMetricsSnapshot {
            searches: self.searches.load(Ordering::Relaxed),
            search_cache_hits: self.search_cache_hits.load(Ordering::Relaxed),
            fetches: self.fetches.load(Ordering::Relaxed),
            fetch_cache_hits: self.fetch_cache_hits.load(Ordering::Relaxed),
            rate_limited: self.rate_limited.load(Ordering::Relaxed),
            tokens_search_out: self.tokens_search_out.load(Ordering::Relaxed),
            tokens_fetch_out: self.tokens_fetch_out.load(Ordering::Relaxed),
            tokens_fetch_total: self.tokens_fetch_total.load(Ordering::Relaxed),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct EngineMetricsSnapshot {
    pub searches: u64,
    pub search_cache_hits: u64,
    pub fetches: u64,
    pub fetch_cache_hits: u64,
    pub rate_limited: u64,
    pub tokens_search_out: u64,
    pub tokens_fetch_out: u64,
    /// Sum of extracted-full token estimates for fetches (before budgeting).
    pub tokens_fetch_total: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct BackendMetrics {
    pub name: String,
    pub ok: u64,
    pub fail: u64,
    pub failure_rate: f64,
    pub ema_ms: f64,
    pub samples: usize,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct FlightMetrics {
    pub leaders: u64,
    pub followers: u64,
    pub promotions: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct PoolMetrics {
    pub size: usize,
    pub hits: u64,
    pub misses: u64,
}

/// Cheap, unauthenticated-safe health view: atomics only (no DB lock,
/// no process spawn), backend *kinds* only (no URLs/hosts).
#[derive(Debug, Clone, Serialize)]
pub struct BreakerSnapshot {
    pub name: String,
    /// closed | open | half_open
    pub state: String,
    pub consecutive_failures: u32,
    pub cooldown_remaining_secs: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct HealthSnapshot {
    pub status: &'static str,
    pub version: &'static str,
    pub backends_kind: Vec<String>,
    pub searches: u64,
    pub search_cache_hits: u64,
    pub fetches: u64,
    pub fetch_cache_hits: u64,
    pub rate_limited: u64,
    pub breakers: Vec<BreakerSnapshot>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MetricsSnapshot {
    pub engine: EngineMetricsSnapshot,
    pub search_flight: FlightMetrics,
    pub fetch_flight: FlightMetrics,
    pub backends: Vec<BackendMetrics>,
    pub cache: crate::cache::CacheStats,
    pub http_pool: PoolMetrics,
    pub rss_bytes: Option<u64>,
    /// Short (8 hex) prefix of the policy fingerprint — identifies the
    /// trust-boundary namespace without exposing configuration.
    pub policy_namespace: String,
    pub backend_fingerprint_short: String,
    pub breakers: Vec<BreakerSnapshot>,
    /// Per-provider budget usage snapshots.
    pub budgets: Vec<crate::budget::BudgetSnapshot>,
}

/// Current process RSS in bytes. Linux: /proc/self/status VmRSS.
/// macOS/other: `ps -o rss=` (KiB). None when unavailable.
pub fn current_rss_bytes() -> Option<u64> {
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                if let Some(kb) = rest
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse::<u64>().ok())
                {
                    return Some(kb * 1024);
                }
            }
        }
    }
    let pid = std::process::id().to_string();
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &pid])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.trim().parse::<u64>().ok().map(|kb| kb * 1024)
}

pub fn percentile(sorted: &[f64], p: f64) -> f64 {
    // Nearest-rank method.
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = ((p / 100.0) * sorted.len() as f64).ceil() as usize;
    let idx = rank.saturating_sub(1).min(sorted.len() - 1);
    sorted[idx]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn percentile_basics() {
        let v: Vec<f64> = (1..=100).map(|i| i as f64).collect();
        assert_eq!(percentile(&v, 50.0), 50.0);
        assert_eq!(percentile(&v, 95.0), 95.0);
        assert_eq!(percentile(&v, 99.0), 99.0);
        assert_eq!(percentile(&[], 95.0), 0.0);
    }
    #[test]
    fn rss_is_some_on_macos_and_linux() {
        let rss =
            current_rss_bytes().expect("ps//proc RSS should be available on supported platforms");
        assert!(
            rss > 0 && rss < 4 * 1024 * 1024 * 1024,
            "implausible RSS {rss}"
        );
    }
}
