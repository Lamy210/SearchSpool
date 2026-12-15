use std::path::PathBuf;

#[derive(Clone)]
pub struct Config {
    /// User-operated SearXNG instance base URLs (JSON format must be enabled
    /// server-side). Never default to a guessed public instance.
    pub searxng_urls: Vec<String>,
    /// GitHub API base override (GHES mirrors / tests); default
    /// `https://api.github.com`. Included in the provider fingerprint.
    pub github_api_base: Option<String>,
    pub brave_api_key: Option<String>,
    /// Mwmbl anonymous backend opt-in (quota 1,000 req/month/IP).
    pub enable_mwmbl: bool,
    pub mwmbl_api_key: Option<String>,
    /// Mojeek API key (env only; backend off unless set).
    pub mojeek_api_key: Option<String>,
    /// Marginalia API key (env only; operator's own key, off unless set).
    pub marginalia_api_key: Option<String>,
    /// Pseudo-relevance feedback extra fan-out (opt-in, default off;
    /// Balanced/Deep/Research only). See change 014.
    pub prf_enabled: bool,
    /// Tor SOCKS5H proxy URL (opt-in, default off). Only
    /// `socks5h://127.0.0.1:<port>` (loopback IP literal) is accepted —
    /// `socks5://` would resolve DNS locally and leak. When set, all
    /// SSRF-guarded fetcher fetches (web_fetch, robots, docs discovery)
    /// go through the external tor daemon and fail closed (never
    /// direct). Search-backend API calls are NOT routed through Tor.
    /// See ADR-0015.
    pub tor_socks5h: Option<String>,
    /// Unofficial DuckDuckGo HTML scraping. Off by default: ToS-grey and
    /// frequently blocked (202/403/CAPTCHA). Serialized when enabled.
    pub allow_unofficial_scrape: bool,
    /// Kill-switch: disable category official-API backends in deep mode.
    pub disable_category_backends: bool,
    pub cache_dir: PathBuf,
    pub search_ttl_secs: i64,
    pub page_ttl_secs: i64,
    pub backend_timeout_fast_ms: u64,
    pub backend_timeout_deep_ms: u64,
    /// Overall search deadlines (fan-out + singleflight wait), all modes.
    pub search_overall_fast_ms: u64,
    pub search_overall_deep_ms: u64,
    /// Hard input limits (P0): oversize inputs are refused, never truncated silently.
    pub max_query_chars: usize,
    pub max_url_chars: usize,
    /// Engine-wide parallel search leaders (backpressure).
    pub search_concurrency: usize,
    /// Per-backend concurrent calls for non-serialized backends.
    pub backend_concurrency: usize,
    /// Max time a search leader waits for a search slot / fetch slot.
    pub queue_timeout_secs: u64,
    /// Extraction (spawn_blocking) wall-clock budget.
    pub extract_timeout_secs: u64,
    /// Whole-batch wall-clock budget (all queries together).
    pub batch_timeout_secs: u64,
    /// L2 cache size cap; oldest entries evicted beyond it.
    pub cache_max_bytes: i64,
    /// Optional Tavily API key (env only).
    pub tavily_api_key: Option<String>,
    pub fetch_timeout_secs: u64,
    pub max_page_bytes: usize,
    pub max_redirects: u8,
    /// Test/dev only: allow fetching loopback/private addresses.
    pub allow_private_addrs: bool,
    pub default_search_tokens: usize,
    pub default_fetch_tokens: usize,
    pub respect_robots: bool,
    pub user_agent: String,
    /// Per-provider daily query caps (provider name → cap).
    /// Empty = use defaults from `budget::default_provider_budgets()`.
    pub budget_daily_caps: std::collections::HashMap<String, u64>,
    /// Per-provider monthly query caps (provider name → cap).
    /// Empty = use defaults from `budget::default_provider_budgets()`.
    pub budget_monthly_caps: std::collections::HashMap<String, u64>,
    /// Kill-switch: disable all budget enforcement.
    pub budget_disabled: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            searxng_urls: vec![],
            github_api_base: None,
            brave_api_key: None,
            enable_mwmbl: false,
            tor_socks5h: None,
            prf_enabled: false,
            mwmbl_api_key: None,
            mojeek_api_key: None,
            marginalia_api_key: None,
            allow_unofficial_scrape: false,
            disable_category_backends: false,
            cache_dir: default_cache_dir(),
            search_ttl_secs: 3600,
            page_ttl_secs: 7 * 24 * 3600,
            backend_timeout_fast_ms: 2500,
            backend_timeout_deep_ms: 8000,
            search_overall_fast_ms: 4000,
            search_overall_deep_ms: 10000,
            max_query_chars: 1000,
            max_url_chars: 4096,
            search_concurrency: 16,
            backend_concurrency: 4,
            queue_timeout_secs: 3,
            extract_timeout_secs: 10,
            batch_timeout_secs: 30,
            cache_max_bytes: 256 * 1024 * 1024,
            tavily_api_key: None,
            fetch_timeout_secs: 15,
            max_page_bytes: 2_000_000,
            max_redirects: 5,
            allow_private_addrs: false,
            default_search_tokens: 1500,
            default_fetch_tokens: 3000,
            respect_robots: true,
            user_agent: concat!(
                "SearchSpool/",
                env!("CARGO_PKG_VERSION"),
                " (+https://github.com/Lamy210/SearchSpool)"
            )
            .to_string(),
            budget_daily_caps: std::collections::HashMap::new(),
            budget_monthly_caps: std::collections::HashMap::new(),
            budget_disabled: false,
        }
    }
}

pub fn default_cache_dir() -> PathBuf {
    if let Ok(d) = std::env::var("SEARCHSPOOL_CACHE_DIR") {
        if !d.is_empty() {
            return PathBuf::from(d);
        }
    }
    if let Ok(x) = std::env::var("XDG_CACHE_HOME") {
        if !x.is_empty() {
            return PathBuf::from(x).join("searchspool");
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".cache").join("searchspool")
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field(
                "searxng_urls",
                &self
                    .searxng_urls
                    .iter()
                    .map(|u| match url::Url::parse(u) {
                        Ok(mut p) => {
                            let _ = p.set_username("");
                            let _ = p.set_password(None);
                            p.set_query(None);
                            format!("{}://{}", p.scheme(), p.host_str().unwrap_or("?"))
                        }
                        Err(_) => "<configured>".to_string(),
                    })
                    .collect::<Vec<_>>(),
            )
            .field(
                "brave_api_key",
                &self.brave_api_key.as_ref().map(|_| "<redacted>"),
            )
            .field(
                "tavily_api_key",
                &self.tavily_api_key.as_ref().map(|_| "<redacted>"),
            )
            .field(
                "mwmbl_api_key",
                &self.mwmbl_api_key.as_ref().map(|_| "<redacted>"),
            )
            .field(
                "mojeek_api_key",
                &self.mojeek_api_key.as_ref().map(|_| "<redacted>"),
            )
            .field(
                "marginalia_api_key",
                &self.marginalia_api_key.as_ref().map(|_| "<redacted>"),
            )
            .field("enable_mwmbl", &self.enable_mwmbl)
            .field("prf_enabled", &self.prf_enabled)
            .field(
                "tor_socks5h",
                &self.tor_socks5h.as_ref().map(|_| "<configured>"),
            )
            .field("allow_unofficial_scrape", &self.allow_unofficial_scrape)
            .field("cache_dir", &self.cache_dir)
            .field("search_ttl_secs", &self.search_ttl_secs)
            .field("page_ttl_secs", &self.page_ttl_secs)
            .finish_non_exhaustive()
    }
}

fn env_list(key: &str) -> Vec<String> {
    std::env::var(key)
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn env_flag(key: &str) -> bool {
    matches!(
        std::env::var(key)
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str(),
        "1" | "true" | "yes"
    )
}

impl Config {
    #[allow(clippy::field_reassign_with_default)]
    pub fn from_env() -> Self {
        let mut c = Config::default();
        c.searxng_urls = env_list("SEARCHSPOOL_SEARXNG_URL");
        c.github_api_base = std::env::var("SEARCHSPOOL_GITHUB_API_BASE")
            .ok()
            .filter(|s| !s.trim().is_empty());
        c.brave_api_key = std::env::var("SEARCHSPOOL_BRAVE_API_KEY")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                std::env::var("BRAVE_SEARCH_API_KEY")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
            });
        // Accept both the all-caps natural spelling and the mixed-case
        // one (review M3 — env names are case-sensitive).
        c.enable_mwmbl =
            env_flag("SEARCHSPOOL_ENABLE_MWMBL") || env_flag("SEARCHSPOOL_ENABLE_MWMBl");
        c.mwmbl_api_key = std::env::var("SEARCHSPOOL_MWMBL_API_KEY")
            .ok()
            .or_else(|| std::env::var("SEARCHSPOOL_MWMBl_API_KEY").ok())
            .filter(|s| !s.trim().is_empty());
        c.mojeek_api_key = std::env::var("SEARCHSPOOL_MOJEEK_API_KEY")
            .ok()
            .filter(|s| !s.trim().is_empty());
        c.marginalia_api_key = std::env::var("SEARCHSPOOL_MARGINALIA_API_KEY")
            .ok()
            .filter(|s| !s.trim().is_empty());
        c.prf_enabled = env_flag("SEARCHSPOOL_PRF");
        c.tor_socks5h = std::env::var("SEARCHSPOOL_TOR_SOCKS5H")
            .ok()
            .filter(|s| !s.trim().is_empty());
        c.tavily_api_key = std::env::var("SEARCHSPOOL_TAVILY_API_KEY")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                std::env::var("TAVILY_API_KEY")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
            });
        if let Ok(v) = std::env::var("SEARCHSPOOL_CACHE_MAX_BYTES") {
            if let Ok(n) = v.parse::<i64>() {
                if n > 0 {
                    c.cache_max_bytes = n;
                }
            }
        }
        if let Ok(v) = std::env::var("SEARCHSPOOL_SEARCH_CONCURRENCY") {
            if let Ok(n) = v.parse::<usize>() {
                if n > 0 {
                    c.search_concurrency = n;
                }
            }
        }
        c.allow_unofficial_scrape = env_flag("SEARCHSPOOL_ALLOW_UNOFFICIAL_SCRAPE");
        c.disable_category_backends = env_flag("SEARCHSPOOL_DISABLE_CATEGORY_BACKENDS");
        c.allow_private_addrs = env_flag("SEARCHSPOOL_ALLOW_PRIVATE_ADDRS");
        if let Ok(v) = std::env::var("SEARCHSPOOL_RESPECT_ROBOTS") {
            c.respect_robots = !matches!(v.to_ascii_lowercase().as_str(), "0" | "false" | "no");
        }
        if let Ok(v) = std::env::var("SEARCHSPOOL_SEARCH_TTL_SECS") {
            if let Ok(n) = v.parse::<i64>() {
                if n >= 0 {
                    c.search_ttl_secs = n;
                }
            }
        }
        if let Ok(v) = std::env::var("SEARCHSPOOL_PAGE_TTL_SECS") {
            if let Ok(n) = v.parse::<i64>() {
                if n >= 0 {
                    c.page_ttl_secs = n;
                }
            }
        }
        c.budget_disabled = env_flag("SEARCHSPOOL_BUDGET_DISABLED");
        // Per-provider daily caps: SEARCHSPOOL_BUDGET_DAILY_<PROVIDER>=<count>
        // e.g. SEARCHSPOOL_BUDGET_DAILY_BRAVE=500
        for (key, val) in std::env::vars() {
            if let Some(provider) = key.strip_prefix("SEARCHSPOOL_BUDGET_DAILY_") {
                if let Ok(n) = val.parse::<u64>() {
                    c.budget_daily_caps.insert(provider.to_ascii_lowercase(), n);
                }
            }
            if let Some(provider) = key.strip_prefix("SEARCHSPOOL_BUDGET_MONTHLY_") {
                if let Ok(n) = val.parse::<u64>() {
                    c.budget_monthly_caps
                        .insert(provider.to_ascii_lowercase(), n);
                }
            }
        }
        c
    }

    /// Human-readable reason when no backend is usable (shown to the agent
    /// instead of silently returning nothing).
    pub fn no_backend_hint(&self) -> String {
        "No search backend configured. Set SEARCHSPOOL_SEARXNG_URL to your own SearXNG instance (with JSON format enabled), \
         set SEARCHSPOOL_BRAVE_API_KEY for the Brave Search API, set SEARCHSPOOL_MOJEEK_API_KEY / SEARCHSPOOL_MARGINALIA_API_KEY for those APIs, set SEARCHSPOOL_ENABLE_MWMBL=1 for the keyless Mwmbl backend, or set SEARCHSPOOL_ALLOW_UNOFFICIAL_SCRAPE=1 to enable the \
         experimental DuckDuckGo HTML fallback (unofficial, may be blocked). See docs/architecture.md.".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_are_safe() {
        let c = Config::default();
        assert!(!c.allow_unofficial_scrape);
        assert!(!c.prf_enabled);
        assert!(!c.allow_private_addrs);
        assert!(c.searxng_urls.is_empty());
        assert!(c.brave_api_key.is_none());
    }
}
