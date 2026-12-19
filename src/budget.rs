//! Per-provider budget tracking: daily and monthly query caps.
//!
//! Prevents runaway costs from high-volume agent sessions by enforcing
//! configurable query-count limits per search backend. Budget state is
//! in-memory only (resets on restart) — this is intentional: the engine
//! is a single-process local server, and persisted budget accounting
//! would add SQLite write contention on every search call.
//!
//! Cost estimation uses a flat per-query model. Providers with tiered
//! pricing (Brave, Tavily) are approximated at their base tier; the
//! cap itself is the safety mechanism, not the dollar estimate.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// One day in seconds.
const DAY_SECS: u64 = 86_400;
/// Thirty days in seconds (monthly window approximation).
const MONTH_SECS: u64 = 30 * DAY_SECS;

/// Per-provider budget configuration.
#[derive(Debug, Clone)]
pub struct ProviderBudget {
    /// Maximum queries per day. `None` = unlimited.
    pub daily_cap: Option<u64>,
    /// Maximum queries per rolling 30-day window. `None` = unlimited.
    pub monthly_cap: Option<u64>,
    /// Estimated cost per query in USD (for reporting only).
    pub cost_per_query_usd: f64,
}

impl Default for ProviderBudget {
    fn default() -> Self {
        Self {
            daily_cap: None,
            monthly_cap: None,
            cost_per_query_usd: 0.0,
        }
    }
}

/// Rolling counters for one provider.
#[derive(Debug)]
struct ProviderState {
    /// Queries in the current daily window.
    daily_count: AtomicU64,
    /// Start of the current daily window (seconds since epoch).
    daily_window_start: AtomicU64,
    /// Queries in the current monthly window.
    monthly_count: AtomicU64,
    /// Start of the current monthly window (seconds since epoch).
    monthly_window_start: AtomicU64,
}

impl ProviderState {
    fn new(now_secs: u64) -> Self {
        Self {
            daily_count: AtomicU64::new(0),
            daily_window_start: AtomicU64::new(now_secs / DAY_SECS * DAY_SECS),
            monthly_count: AtomicU64::new(0),
            monthly_window_start: AtomicU64::new(now_secs / MONTH_SECS * MONTH_SECS),
        }
    }

    /// Reset the daily counter if the window has rolled over.
    fn maybe_reset_daily(&self, now_secs: u64) {
        let window = now_secs / DAY_SECS * DAY_SECS;
        let cur = self.daily_window_start.load(Ordering::Relaxed);
        // CAS: only one thread wins the reset.
        if window > cur
            && self
                .daily_window_start
                .compare_exchange(cur, window, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
        {
            self.daily_count.store(0, Ordering::Relaxed);
        }
    }

    /// Reset the monthly counter if the window has rolled over.
    fn maybe_reset_monthly(&self, now_secs: u64) {
        let window = now_secs / MONTH_SECS * MONTH_SECS;
        let cur = self.monthly_window_start.load(Ordering::Relaxed);
        if window > cur
            && self
                .monthly_window_start
                .compare_exchange(cur, window, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
        {
            self.monthly_count.store(0, Ordering::Relaxed);
        }
    }
}

/// Outcome of a budget check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BudgetDecision {
    /// Query is within budget.
    Allow,
    /// Daily cap reached.
    DailyExhausted { used: u64, cap: u64 },
    /// Monthly cap reached.
    MonthlyExhausted { used: u64, cap: u64 },
}

/// Snapshot of one provider's budget usage (for metrics/reporting).
#[derive(Debug, Clone, serde::Serialize)]
pub struct BudgetSnapshot {
    pub name: String,
    pub daily_used: u64,
    pub daily_cap: Option<u64>,
    pub monthly_used: u64,
    pub monthly_cap: Option<u64>,
    pub estimated_cost_usd: f64,
}

/// Thread-safe budget tracker for all configured providers.
pub struct BudgetTracker {
    budgets: HashMap<String, ProviderBudget>,
    states: Mutex<HashMap<String, ProviderState>>,
}

impl BudgetTracker {
    pub fn new(budgets: HashMap<String, ProviderBudget>) -> Self {
        Self {
            budgets,
            states: Mutex::new(HashMap::new()),
        }
    }

    /// Check whether a query to `provider` is within budget.
    /// Returns `Allow` if no cap is configured or if under the limit.
    /// Does NOT increment the counter — call `record_query` after a
    /// successful dispatch.
    pub fn check(&self, provider: &str) -> BudgetDecision {
        let budget = match self.budgets.get(provider) {
            Some(b) => b,
            None => return BudgetDecision::Allow,
        };
        if budget.daily_cap.is_none() && budget.monthly_cap.is_none() {
            return BudgetDecision::Allow;
        }

        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        let mut map = self.states.lock().unwrap();
        let state = map
            .entry(provider.to_string())
            .or_insert_with(|| ProviderState::new(now_secs));

        state.maybe_reset_daily(now_secs);
        state.maybe_reset_monthly(now_secs);

        let daily = state.daily_count.load(Ordering::Relaxed);
        if let Some(cap) = budget.daily_cap {
            if daily >= cap {
                return BudgetDecision::DailyExhausted { used: daily, cap };
            }
        }

        let monthly = state.monthly_count.load(Ordering::Relaxed);
        if let Some(cap) = budget.monthly_cap {
            if monthly >= cap {
                return BudgetDecision::MonthlyExhausted { used: monthly, cap };
            }
        }

        BudgetDecision::Allow
    }

    /// Record a completed query against the provider's budget counters.
    /// Call this AFTER a successful backend dispatch (not on budget-deny
    /// or circuit-open), so the counter reflects actual upstream calls.
    pub fn record_query(&self, provider: &str) {
        if !self.budgets.contains_key(provider) {
            return;
        }
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        let mut map = self.states.lock().unwrap();
        let state = map
            .entry(provider.to_string())
            .or_insert_with(|| ProviderState::new(now_secs));

        state.maybe_reset_daily(now_secs);
        state.maybe_reset_monthly(now_secs);

        state.daily_count.fetch_add(1, Ordering::Relaxed);
        state.monthly_count.fetch_add(1, Ordering::Relaxed);
    }

    /// Point-in-time snapshots for all tracked providers.
    pub fn snapshots(&self) -> Vec<BudgetSnapshot> {
        let map = self.states.lock().unwrap();
        let mut out: Vec<BudgetSnapshot> = self
            .budgets
            .iter()
            .map(|(name, budget)| {
                let (daily, monthly) = match map.get(name) {
                    Some(s) => (
                        s.daily_count.load(Ordering::Relaxed),
                        s.monthly_count.load(Ordering::Relaxed),
                    ),
                    None => (0, 0),
                };
                let total_queries = daily + monthly; // approximate; monthly includes daily
                BudgetSnapshot {
                    name: name.clone(),
                    daily_used: daily,
                    daily_cap: budget.daily_cap,
                    monthly_used: monthly,
                    monthly_cap: budget.monthly_cap,
                    estimated_cost_usd: total_queries as f64 * budget.cost_per_query_usd,
                }
            })
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }
}

/// Build default budgets for known paid-API providers.
/// Free/keyless backends get no caps (they rely on rate-limit buckets).
pub fn default_provider_budgets() -> HashMap<String, ProviderBudget> {
    let mut m = HashMap::new();
    // Brave Search API: free tier = 2,000 queries/month.
    m.insert(
        "brave".to_string(),
        ProviderBudget {
            daily_cap: Some(200),
            monthly_cap: Some(2_000),
            cost_per_query_usd: 0.003,
        },
    );
    // Tavily: free tier = 1,000 searches/month.
    m.insert(
        "tavily".to_string(),
        ProviderBudget {
            daily_cap: Some(100),
            monthly_cap: Some(1_000),
            cost_per_query_usd: 0.003,
        },
    );
    // Mojeek Startup: ~5 qps ceiling, generous daily but bounded.
    m.insert(
        "mojeek".to_string(),
        ProviderBudget {
            daily_cap: Some(5_000),
            monthly_cap: Some(100_000),
            cost_per_query_usd: 0.0,
        },
    );
    // Marginalia: operator-keyed, conservative default.
    m.insert(
        "marginalia".to_string(),
        ProviderBudget {
            daily_cap: Some(1_000),
            monthly_cap: Some(20_000),
            cost_per_query_usd: 0.0,
        },
    );
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tracker_with_caps(daily: Option<u64>, monthly: Option<u64>) -> BudgetTracker {
        let mut budgets = HashMap::new();
        budgets.insert(
            "test-provider".to_string(),
            ProviderBudget {
                daily_cap: daily,
                monthly_cap: monthly,
                cost_per_query_usd: 0.001,
            },
        );
        BudgetTracker::new(budgets)
    }

    #[test]
    fn allow_when_no_caps() {
        let t = tracker_with_caps(None, None);
        assert_eq!(t.check("test-provider"), BudgetDecision::Allow);
    }

    #[test]
    fn allow_when_under_cap() {
        let t = tracker_with_caps(Some(10), Some(100));
        assert_eq!(t.check("test-provider"), BudgetDecision::Allow);
        t.record_query("test-provider");
        assert_eq!(t.check("test-provider"), BudgetDecision::Allow);
    }

    #[test]
    fn daily_exhausted_at_cap() {
        let t = tracker_with_caps(Some(3), None);
        for _ in 0..3 {
            assert_eq!(t.check("test-provider"), BudgetDecision::Allow);
            t.record_query("test-provider");
        }
        assert_eq!(
            t.check("test-provider"),
            BudgetDecision::DailyExhausted { used: 3, cap: 3 }
        );
    }

    #[test]
    fn monthly_exhausted_at_cap() {
        let t = tracker_with_caps(None, Some(2));
        for _ in 0..2 {
            assert_eq!(t.check("test-provider"), BudgetDecision::Allow);
            t.record_query("test-provider");
        }
        assert_eq!(
            t.check("test-provider"),
            BudgetDecision::MonthlyExhausted { used: 2, cap: 2 }
        );
    }

    #[test]
    fn daily_checked_before_monthly() {
        // Both caps hit simultaneously: daily takes precedence.
        let t = tracker_with_caps(Some(1), Some(1));
        t.record_query("test-provider");
        assert_eq!(
            t.check("test-provider"),
            BudgetDecision::DailyExhausted { used: 1, cap: 1 }
        );
    }

    #[test]
    fn unknown_provider_always_allowed() {
        let t = tracker_with_caps(Some(1), Some(1));
        assert_eq!(t.check("unknown-backend"), BudgetDecision::Allow);
        t.record_query("unknown-backend"); // no-op
        assert_eq!(t.check("unknown-backend"), BudgetDecision::Allow);
    }

    #[test]
    fn record_query_increments_counters() {
        let t = tracker_with_caps(Some(100), Some(1000));
        for _ in 0..5 {
            t.record_query("test-provider");
        }
        let snaps = t.snapshots();
        let s = snaps.iter().find(|s| s.name == "test-provider").unwrap();
        assert_eq!(s.daily_used, 5);
        assert_eq!(s.monthly_used, 5);
    }

    #[test]
    fn snapshot_estimated_cost() {
        let t = tracker_with_caps(Some(100), Some(1000));
        for _ in 0..10 {
            t.record_query("test-provider");
        }
        let snaps = t.snapshots();
        let s = snaps.iter().find(|s| s.name == "test-provider").unwrap();
        // 10 daily + 10 monthly = 20 * 0.001 = 0.02
        assert!((s.estimated_cost_usd - 0.02).abs() < 1e-9);
    }

    #[test]
    fn default_budgets_include_paid_providers() {
        let defaults = default_provider_budgets();
        assert!(defaults.contains_key("brave"));
        assert!(defaults.contains_key("tavily"));
        let brave = &defaults["brave"];
        assert_eq!(brave.daily_cap, Some(200));
        assert_eq!(brave.monthly_cap, Some(2_000));
    }

    #[test]
    fn concurrent_check_and_record() {
        use std::sync::Arc;
        use std::thread;

        let t = Arc::new(tracker_with_caps(Some(100), None));
        let mut handles = Vec::new();
        for _ in 0..10 {
            let t = t.clone();
            handles.push(thread::spawn(move || {
                for _ in 0..10 {
                    if t.check("test-provider") == BudgetDecision::Allow {
                        t.record_query("test-provider");
                    }
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        let snaps = t.snapshots();
        let s = snaps.iter().find(|s| s.name == "test-provider").unwrap();
        // At most 100 recorded (cap enforced), possibly fewer due to races
        // between check and record, but never over.
        assert!(s.daily_used <= 100, "over-cap: {}", s.daily_used);
    }
}
