pub mod arxiv;
pub mod brave;
pub mod crates;
pub mod ddg;
pub mod github;
pub mod hex;
pub mod llmstxt;
pub mod marginalia;
pub mod mojeek;
pub mod mwmbl;
pub mod npm;
pub mod openalex;
pub mod openapi;
pub mod osv;
pub mod pkgdocs;
pub mod pypi;
pub mod searxng;
pub mod tavily;

use crate::model::SearchResult;
use std::future::Future;
use std::pin::Pin;

pub type BoxFut<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Typed backend failures. Messages sent to agents must stay generic:
/// never echo upstream response bodies (they may contain secrets or
/// attacker-controlled text). See docs/security.md.
#[derive(Debug, Clone)]
pub enum BackendError {
    RateLimited {
        retry_after_secs: Option<u64>,
    },
    Blocked,
    /// SearXNG instance exists but JSON format is disabled (HTTP 403).
    DisabledFormat,
    Auth,
    Timeout,
    CircuitOpen,
    /// Per-provider daily or monthly budget cap exhausted.
    BudgetExhausted {
        provider: String,
        daily_used: Option<u64>,
        daily_cap: Option<u64>,
        monthly_used: Option<u64>,
        monthly_cap: Option<u64>,
    },
    Parse(String),
    Transport(String),
    Empty,
}

impl BackendError {
    pub fn kind(&self) -> &'static str {
        match self {
            BackendError::RateLimited { .. } => "rate_limited",
            BackendError::Blocked => "blocked",
            BackendError::DisabledFormat => "format_disabled",
            BackendError::Auth => "auth_failed",
            BackendError::Timeout => "timeout",
            BackendError::CircuitOpen => "circuit_open",
            BackendError::BudgetExhausted { .. } => "budget_exhausted",
            BackendError::Parse(_) => "parse_error",
            BackendError::Transport(_) => "transport_error",
            BackendError::Empty => "empty",
        }
    }
    pub fn user_message(&self) -> String {
        match self {
            BackendError::RateLimited {
                retry_after_secs: Some(s),
            } => format!("rate limited (retry after {s}s)"),
            BackendError::RateLimited {
                retry_after_secs: None,
            } => "rate limited".into(),
            BackendError::Blocked => "blocked by upstream (likely bot protection)".into(),
            BackendError::DisabledFormat => {
                "upstream has JSON format disabled (SearXNG: enable formats: [json])".into()
            }
            BackendError::Auth => "upstream authentication failed (check API key)".into(),
            BackendError::Timeout => "upstream timed out".into(),
            BackendError::CircuitOpen => {
                "provider temporarily unavailable (circuit breaker open)".into()
            }
            BackendError::BudgetExhausted {
                provider,
                daily_used,
                daily_cap,
                monthly_used,
                monthly_cap,
            } => {
                let mut parts = vec![format!("{provider} budget exhausted")];
                if let (Some(used), Some(cap)) = (daily_used, daily_cap) {
                    parts.push(format!("daily {used}/{cap}"));
                }
                if let (Some(used), Some(cap)) = (monthly_used, monthly_cap) {
                    parts.push(format!("monthly {used}/{cap}"));
                }
                parts.join("; ")
            }
            BackendError::Parse(m) => format!("upstream parse error: {m}"),
            BackendError::Transport(m) => format!("upstream transport error: {m}"),
            BackendError::Empty => "empty response".into(),
        }
    }
}

impl std::fmt::Display for BackendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.user_message())
    }
}
impl std::error::Error for BackendError {}

pub fn map_reqwest_err(e: &reqwest::Error) -> BackendError {
    // NEVER surface reqwest::Error's Display: it embeds the full request
    // URL (query string, configured base URL path/query secrets). Map to
    // closed generic kinds only (review H-1). Verified empirically:
    // passwords are redacted by reqwest, but query strings are not.
    if e.is_timeout() {
        BackendError::Timeout
    } else if e.is_connect() {
        BackendError::Transport("connection failed".into())
    } else if let Some(status) = e.status() {
        BackendError::Transport(format!("upstream HTTP {}", status.as_u16()))
    } else if e.is_request() {
        BackendError::Transport("request failed".into())
    } else {
        BackendError::Transport("transport error".into())
    }
}

/// Parse a Retry-After header value: delta-seconds or IMF-fixdate
/// (e.g. "Wed, 21 Oct 2015 07:28:00 GMT"). Returns seconds from now.
pub fn parse_retry_after(v: &str) -> Option<u64> {
    let t = v.trim();
    if let Ok(n) = t.parse::<u64>() {
        return Some(n);
    }
    let parts: Vec<&str> = t.split_whitespace().collect();
    // ["Wed,", "21", "Oct", "2015", "07:28:00", "GMT"]
    if parts.len() < 5 {
        return None;
    }
    let day: u64 = parts[1].parse().ok()?;
    let month: u64 = match parts[2] {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => return None,
    };
    let year: i64 = parts[3].parse().ok()?;
    let time: Vec<u64> = parts[4].split(':').filter_map(|x| x.parse().ok()).collect();
    if time.len() != 3 {
        return None;
    }
    // days-from-civil (Howard Hinnant's algorithm)
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy as i64;
    let days = era * 146097 + doe - 719468;
    let epoch = days * 86400 + (time[0] * 3600 + time[1] * 60 + time[2]) as i64;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    Some(epoch.saturating_sub(now).max(0) as u64)
}

pub fn status_error(status: reqwest::StatusCode, retry_after: Option<&str>) -> BackendError {
    use reqwest::StatusCode;
    match status {
        StatusCode::TOO_MANY_REQUESTS => BackendError::RateLimited {
            retry_after_secs: retry_after.and_then(parse_retry_after),
        },
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => BackendError::Blocked,
        StatusCode::REQUEST_TIMEOUT | StatusCode::GATEWAY_TIMEOUT => BackendError::Timeout,
        StatusCode::SERVICE_UNAVAILABLE => BackendError::RateLimited {
            retry_after_secs: None,
        },
        _ => BackendError::Transport(format!("HTTP {}", status.as_u16())),
    }
}

/// Extract an origin (scheme://host[:port]) from a query token that is a
/// URL or a bare host/domain (docs-category backends: llms.txt / OpenAPI
/// discovery need a concrete target host). Returns None when the query
/// names no host — those backends then report Empty instead of guessing.
/// The returned URL is a fetch TARGET only: every actual fetch still goes
/// through the SSRF-guarded Fetcher (docs/security.md).
pub fn extract_origin_from_query(query: &str) -> Option<url::Url> {
    const FILE_EXTS: &[&str] = &[".json", ".yaml", ".yml", ".txt", ".md", ".html", ".htm"];
    for raw in query.split_whitespace() {
        let tok = raw.trim_matches(|c: char| {
            matches!(
                c,
                '"' | '\'' | '`' | '<' | '>' | '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';'
            )
        });
        if tok.is_empty() {
            continue;
        }
        // Full URL token.
        if let Ok(u) = url::Url::parse(tok) {
            if (u.scheme() == "http" || u.scheme() == "https") && u.host_str().is_some() {
                let mut origin = u.clone();
                // Origin only: no userinfo (credentials must never ride
                // along as a fetch target), path, query or fragment.
                let _ = origin.set_username("");
                let _ = origin.set_password(None);
                origin.set_path("");
                origin.set_query(None);
                origin.set_fragment(None);
                return Some(origin);
            }
        }
        // Bare host/domain token (optionally with port and/or path).
        let hostpath = tok.trim_end_matches('/');
        let hostpart = hostpath.split('/').next().unwrap_or("");
        // Strip a numeric :port suffix for the host-shape checks (the
        // port itself stays in `hostpath` for URL construction below).
        let hostonly = match hostpart.rsplit_once(':') {
            Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) && h.contains('.') => h,
            _ => hostpart,
        };
        let low = hostonly.to_ascii_lowercase();
        if FILE_EXTS.iter().any(|e| low.ends_with(e)) {
            continue;
        }
        if crate::rank::query_version(&low).is_some() {
            continue;
        }
        let valid_host = hostonly.contains('.')
            && hostonly
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == ':')
            && hostonly
                .rsplit('.')
                .next()
                .map(|tld| {
                    tld.len() >= 2
                        && tld
                            .chars()
                            .all(|c| c.is_ascii_alphabetic() || c.is_ascii_digit())
                })
                .unwrap_or(false)
            && !hostonly.starts_with('.')
            && !hostonly.contains("..");
        if valid_host {
            // Origin = scheme://host[:port] only (hostpart carries the
            // optional port); any path in the token is dropped so
            // `/llms.txt` appends at the root, not after the path.
            if let Ok(mut u) = url::Url::parse(&format!("https://{hostpart}")) {
                u.set_path("");
                return Some(u);
            }
        }
    }
    None
}

/// A pluggable search backend returning a normalized ranked list.
/// `source` attribution is preserved end-to-end (never silently blended).
pub trait SearchBackend: Send + Sync {
    fn name(&self) -> &str;
    /// Whether this backend may be fanned out in parallel or must be
    /// serialized (unofficial scraping: never fan out scrape requests).
    fn serialized(&self) -> bool {
        false
    }
    fn search<'a>(
        &'a self,
        query: &'a str,
        count: usize,
        lang: &'a str,
    ) -> BoxFut<'a, Result<Vec<SearchResult>, BackendError>>;
}

/// Read a backend response body with a hard decoded-size cap.
/// Backend `.json()`/`.text()` helpers read unbounded bodies — a
/// compromised or buggy upstream must not balloon memory (review M5).
pub async fn read_capped(
    mut resp: reqwest::Response,
    max_bytes: usize,
) -> Result<Vec<u8>, BackendError> {
    let mut buf: Vec<u8> = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| map_reqwest_err(&e))? {
        if buf.len() + chunk.len() > max_bytes {
            return Err(BackendError::Transport(format!(
                "backend response exceeds {max_bytes} byte cap"
            )));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

pub fn retry_after_header(resp: &reqwest::Response) -> Option<String> {
    resp.headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
}
