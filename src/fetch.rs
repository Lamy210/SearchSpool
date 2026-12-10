use crate::config::Config;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Mutex;
use std::time::Duration;
use url::Url;

#[derive(Debug, Clone)]
pub struct Fetched {
    pub final_url: String,
    pub body: Vec<u8>,
    pub content_type: String,
    pub is_html: bool,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub cache_control: Option<String>,
    pub vary: Option<String>,
    /// True when the server answered 304 to a conditional request
    /// (body is empty; caller should serve its cached copy).
    pub not_modified: bool,
}

impl Fetched {
    /// True when `Cache-Control` contains directive `name` (token before
    /// any `=value`, case-insensitive).
    fn has_directive(&self, name: &str) -> bool {
        self.cache_control
            .as_deref()
            .map(|cc| {
                cc.split(',').any(|d| {
                    d.trim()
                        .split('=')
                        .next()
                        .unwrap_or("")
                        .trim()
                        .eq_ignore_ascii_case(name)
                })
            })
            .unwrap_or(false)
    }
    pub fn cache_no_cache(&self) -> bool {
        self.has_directive("no-cache")
    }
    pub fn cache_no_store(&self) -> bool {
        self.has_directive("no-store")
    }
    /// `must-revalidate` (or `proxy-revalidate` for shared caches): once
    /// stale, the response MUST be revalidated before use — stale-if-error
    /// serving is therefore forbidden for such rows (ADR-0014 addendum).
    /// `s-maxage` also implies `proxy-revalidate` for shared caches
    /// (RFC 9111 §5.2.2.9) — the daemon is one, so it counts too.
    pub fn cache_must_revalidate(&self) -> bool {
        self.has_directive("must-revalidate")
            || self.has_directive("proxy-revalidate")
            || self.has_directive("s-maxage")
    }
    /// `private`: response is for a single user; a shared cache must not
    /// store it. The daemon is a potentially shared cache, so treat it
    /// like `no-store` for persistence.
    pub fn cache_private(&self) -> bool {
        self.has_directive("private")
    }
    /// Persisting this response is forbidden (`no-store` or `private`).
    pub fn cache_do_not_store(&self) -> bool {
        self.cache_no_store() || self.cache_private()
    }
    /// Effective freshness lifetime: `s-maxage` wins over `max-age` for
    /// shared caches (the daemon), per RFC 9111 §5.2.2.3.
    pub fn cache_max_age(&self) -> Option<i64> {
        let cc = self.cache_control.as_deref()?;
        for key in ["s-maxage=", "max-age="] {
            for d in cc.split(',') {
                let lower = d.trim().to_ascii_lowercase().replace(' ', "");
                if let Some(v) = lower.strip_prefix(key) {
                    let v = v.trim_matches('"');
                    if let Ok(n) = v.parse::<i64>() {
                        return Some(n.max(0));
                    }
                }
            }
        }
        None
    }
    #[allow(clippy::too_many_arguments)]
    fn new(
        final_url: String,
        body: Vec<u8>,
        content_type: String,
        is_html: bool,
        etag: Option<String>,
        last_modified: Option<String>,
        cache_control: Option<String>,
        vary: Option<String>,
    ) -> Self {
        Self {
            final_url,
            body,
            content_type,
            is_html,
            etag,
            last_modified,
            cache_control,
            vary,
            not_modified: false,
        }
    }
}

/// Validators for conditional GET (ETag / Last-Modified revalidation).
#[derive(Debug, Clone, Default)]
pub struct FetchValidators {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    /// Canonical URL the validators belong to. Sent ONLY on a hop whose
    /// canonical URL equals this (never leaked to other redirect targets).
    pub expected_canonical: Option<String>,
}

/// True for any address that must never be fetched by default:
/// loopback, private, link-local (incl. 169.254.169.254 metadata),
/// CGNAT 100.64/10, multicast, broadcast, unspecified, documentation
/// TEST-NETs, benchmarking 198.18/15, IPv6 ULA/site-local/doc, and
/// IPv4-mapped IPv6 wrapping any of the above.
pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_blocked_v4(v4);
            }
            // ::1, ::, fe80::/10, fc00::/7, fec0::/10, ff00::/8, 2001:db8::/32
            let seg = v6.segments();
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (seg[0] & 0xffc0) == 0xfe80
                || (seg[0] & 0xfe00) == 0xfc00
                || (seg[0] & 0xffc0) == 0xfec0
                || (seg[0] == 0x2001 && seg[1] == 0x0db8)
        }
    }
}

fn is_blocked_v4(v4: std::net::Ipv4Addr) -> bool {
    let o = v4.octets();
    v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_multicast()
        || v4.is_broadcast()
        || v4.is_unspecified()
        || (o[0] == 100 && (o[1] & 0xc0) == 0x40) // 100.64.0.0/10 CGNAT
        || (o[0] == 198 && (o[1] & 0xfe) == 18) // 198.18.0.0/15 benchmarking
        || (o[0] == 192 && o[1] == 0 && o[2] == 0) // 192.0.0.0/24
        || (o[0] == 192 && o[1] == 0 && o[2] == 2) // TEST-NET-1
        || (o[0] == 198 && o[1] == 51 && o[2] == 100) // TEST-NET-2
        || (o[0] == 203 && o[1] == 0 && o[2] == 113) // TEST-NET-3
        || (o[0] == 240) // reserved (incl. 255.255.255.255 handled above)
        || o[0] == 0 // 0.0.0.0/8 "this host"
}

/// RFC 9309 access-result mapping for a robots.txt fetch:
/// (rules, cache TTL secs if cacheable).
/// 2xx -> parsed rules (3600s); 404/other-4xx unavailable -> allow-all
/// (404 cached, 429 uncached transient); 401/403 are 4xx under RFC 9309
/// 2.3.1.3 ("MAY access any") so they follow the 4xx arm — NOTE this
/// supersedes our earlier Google-style 401/403-disallow choice;
/// 5xx/network unreachable (2.3.1.4) -> complete disallow (5xx cached
/// 300s, transport errors this-call only, uncached).
/// Anchored prefixes of OUR OWN transient transport error producers in
/// this module (never free substring matching: origin-controlled text
/// such as a Content-Type header echoes into some messages and must not
/// be able to forge eligibility — review H2).
pub(crate) fn is_transport_fetch_error(e: &str) -> bool {
    e.starts_with("upstream timeout")
        || e.starts_with("upstream request failed")
        || e.starts_with("upstream body read failed")
        || e.starts_with("DNS lookup")
        || e.starts_with("DNS returned")
}

fn robots_outcome(res: &Result<Fetched, String>) -> (RobotsRules, Option<u64>) {
    match res {
        Ok(f) if !f.not_modified => (parse_robots(&String::from_utf8_lossy(&f.body)), Some(3600)),
        Ok(_) => (RobotsRules::default(), None),
        Err(e) if e == "upstream HTTP 429" => (RobotsRules::default(), None),
        Err(e) if e.starts_with("upstream HTTP 4") => (RobotsRules::default(), Some(3600)),
        Err(e) if e.starts_with("upstream HTTP 5") => (
            RobotsRules {
                disallow: vec!["/".to_string()],
                allow: vec![],
                unreachable: false,
            },
            Some(300),
        ),
        Err(e) if is_transport_fetch_error(e) => (
            // Genuine transport failure (connection refused, DNS error,
            // timeout): origin may simply be down. Flagged `unreachable`
            // so callers can tell this from an explicit disallow
            // (stale-if-error eligibility depends on it — ADR-0014).
            RobotsRules {
                disallow: vec!["/".to_string()],
                allow: vec![],
                unreachable: true,
            },
            None,
        ),
        Err(_) => (
            // Every other robots-fetch failure (oversize, unsupported
            // content type, redirect/policy refusals incl. resolves-to-
            // non-public): fail closed as a plain disallow, NEVER
            // `unreachable` — these are not "origin down" (review H2).
            RobotsRules {
                disallow: vec!["/".to_string()],
                allow: vec![],
                unreachable: false,
            },
            None,
        ),
    }
}

#[derive(Debug, Clone, Default)]
struct RobotsRules {
    disallow: Vec<String>,
    allow: Vec<String>,
    /// True only for transient transport failures of the robots fetch
    /// itself (never cached): the origin could not be reached at all,
    /// as opposed to an explicit `Disallow:` (or cached 5xx) rule.
    unreachable: bool,
}

/// Outcome of a robots policy check. `Unreachable` is distinct from
/// `Disallowed`: the fetch still fails closed, but stale-if-error may
/// serve a previously validated copy (ADR-0014).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RobotsDecision {
    Allowed,
    Disallowed,
    Unreachable,
}

/// robots.txt pattern match: `*` matches any sequence, trailing `$`
/// anchors to end-of-path; otherwise the pattern is a prefix match.
fn robots_pattern_matches(pattern: &str, path: &str) -> bool {
    let anchored = pattern.ends_with('$');
    let pat = if anchored {
        &pattern[..pattern.len() - 1]
    } else {
        pattern
    };
    if !pat.contains('*') {
        return if anchored {
            path == pat
        } else {
            path.starts_with(pat)
        };
    }
    // Glob match with prefix semantics (match need not consume all path
    // unless anchored).
    let (p, s): (Vec<char>, Vec<char>) = (pat.chars().collect(), path.chars().collect());
    let (mut pi, mut si) = (0usize, 0usize);
    let (mut star, mut mark) = (usize::MAX, 0usize);
    while si < s.len() {
        if pi < p.len() && p[pi] == s[si] {
            pi += 1;
            si += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = pi;
            mark = si;
            pi += 1;
        } else if star != usize::MAX {
            pi = star + 1;
            mark += 1;
            si = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len() || !anchored
}

fn decision_for(rules: &RobotsRules, path: &str) -> RobotsDecision {
    if rules.unreachable {
        RobotsDecision::Unreachable
    } else if rules.is_allowed(path) {
        RobotsDecision::Allowed
    } else {
        RobotsDecision::Disallowed
    }
}

impl RobotsRules {
    fn is_allowed(&self, path: &str) -> bool {
        let mut best: i32 = -1;
        let mut allowed = true;
        for a in &self.allow {
            if robots_pattern_matches(a, path) && (a.len() as i32) > best {
                best = a.len() as i32;
                allowed = true;
            }
        }
        for d in &self.disallow {
            if !d.is_empty() && robots_pattern_matches(d, path) && (d.len() as i32) > best {
                best = d.len() as i32;
                allowed = false;
            }
        }
        allowed
    }
}

fn parse_robots(text: &str) -> RobotsRules {
    let mut rules = RobotsRules::default();
    let mut applies = false;
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let (k, v) = (k.trim().to_ascii_lowercase(), v.trim().to_string());
        match k.as_str() {
            "user-agent" => {
                applies = v == "*" || v.eq_ignore_ascii_case("searchspool");
            }
            "disallow" if applies => rules.disallow.push(v),
            "allow" if applies => rules.allow.push(v),
            _ => {}
        }
    }
    rules
}

/// SSRF-safe fetcher: scheme allowlist, resolve-all + refuse-if-any-blocked,
/// connection pinned to a validated address via reqwest `resolve()`
/// (hostname preserved for SNI/cert/Host), manual redirect loop with full
/// re-validation per hop, https→http downgrade refused, no cookies/auth,
/// decoded-size cap, total+connect timeouts, no proxy (a proxy would
/// re-resolve and void pinning).
struct RobotsCell {
    state: Mutex<Option<RobotsRules>>,
    notify: tokio::sync::Notify,
}

impl RobotsCell {
    fn new() -> Self {
        Self {
            state: Mutex::new(None),
            notify: tokio::sync::Notify::new(),
        }
    }
    fn set(&self, v: RobotsRules) {
        let mut s = self.state.lock().unwrap();
        if s.is_none() {
            *s = Some(v);
        }
        drop(s);
        self.notify.notify_waiters();
    }
    async fn wait(&self) -> RobotsRules {
        loop {
            let notified = std::pin::pin!(self.notify.notified());
            let mut notified = notified;
            let _ = notified.as_mut().enable();
            if let Some(v) = self.state.lock().unwrap().clone() {
                return v;
            }
            notified.await;
        }
    }
}

type RobotsFlightMap = std::sync::Arc<Mutex<HashMap<String, std::sync::Arc<RobotsCell>>>>;

struct RobotsGuard {
    map: Option<RobotsFlightMap>,
    key: Option<String>,
    cell: std::sync::Arc<RobotsCell>,
    finished: bool,
}

impl RobotsGuard {
    fn finish(mut self, v: RobotsRules) {
        self.cell.set(v);
        self.finished = true;
        self.remove_entry();
    }
    fn remove_entry(&mut self) {
        if let (Some(map), Some(key)) = (self.map.take(), self.key.take()) {
            let mut m = map.lock().unwrap();
            if m.get(&key)
                .map(|c| std::sync::Arc::ptr_eq(c, &self.cell))
                .unwrap_or(false)
            {
                m.remove(&key);
            }
        }
    }
}

impl Drop for RobotsGuard {
    fn drop(&mut self) {
        if !self.finished {
            self.cell.set(RobotsRules::default());
            self.remove_entry();
        }
    }
}

fn header_opt(resp: &reqwest::Response, name: reqwest::header::HeaderName) -> Option<String> {
    resp.headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
}

/// Decode a fetched body honoring BOM and the declared charset
/// (WHATWG encoding labels via encoding_rs: Shift_JIS/EUC-JP/ISO-2022-JP
/// for Japanese pages, windows-31j, etc.). Falls back to lossy UTF-8.
pub fn decode_body(bytes: &[u8], content_type: &str) -> String {
    if let Some((enc, _)) = encoding_rs::Encoding::for_bom(bytes) {
        return enc.decode(bytes).0.into_owned();
    }
    let label = content_type.split(';').find_map(|part| {
        // Tolerate spaces around '=' and single/double quotes.
        let p = part.trim().to_ascii_lowercase().replace(' ', "");
        p.strip_prefix("charset=")
            .map(|v| v.trim().trim_matches(['"', '\'']).to_string())
    });
    if let Some(enc) = label
        .as_deref()
        .and_then(|l| encoding_rs::Encoding::for_label(l.as_bytes()))
    {
        return enc.decode(bytes).0.into_owned();
    }
    String::from_utf8_lossy(bytes).into_owned()
}

/// Tor mode state (ADR-0015): external tor daemon via SOCKS5H only.
#[derive(Debug, Clone)]
pub enum TorState {
    Disabled,
    Enabled(String),
    /// Configured but invalid — every fetch fails closed with a clear error.
    Invalid,
}

/// Validate a Tor SOCKS proxy URL: `socks5h` scheme ONLY (remote DNS —
/// `socks5://` resolves locally and leaks), loopback IP-literal host,
/// explicit port, no credentials.
pub fn tor_proxy_valid(addr: &str) -> bool {
    let Ok(u) = Url::parse(addr) else {
        return false;
    };
    if u.scheme() != "socks5h"
        || u.port().is_none()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return false;
    }
    // NOTE: for non-special schemes the url crate reports IP literals
    // as Host::Domain, so parse the host string explicitly.
    let host_str = u.host_str().unwrap_or("");
    let host_str = host_str.trim_start_matches('[').trim_end_matches(']');
    match host_str.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => ip.octets()[0] == 127,
        Ok(IpAddr::V6(ip)) => ip.is_loopback(),
        Err(_) => false,
    }
}

pub struct Fetcher {
    cfg: Config,
    robots_cache: Mutex<HashMap<String, (RobotsRules, std::time::Instant, u64)>>,
    /// reqwest Client pool keyed by (host, validated SocketAddr): reuses
    /// connections per pinned origin while preserving SSRF pinning (the
    /// resolver pin is per-client via `resolve(host, addr)`).
    clients: Mutex<HashMap<(String, SocketAddr), reqwest::Client>>,
    pool_hits: std::sync::atomic::AtomicU64,
    pool_misses: std::sync::atomic::AtomicU64,
    /// In-flight robots.txt fetches coalesced per origin (singleflight).
    robots_flight: RobotsFlightMap,
    /// Bounds ALL raw fetches (pages + robots) through this fetcher.
    sem: std::sync::Arc<tokio::sync::Semaphore>,
    /// Tor mode (ADR-0015): separate client + semaphore, never pooled
    /// with clearnet clients, never falls back to direct connections.
    tor: TorState,
    tor_sem: std::sync::Arc<tokio::sync::Semaphore>,
    tor_client: Mutex<Option<reqwest::Client>>,
}

impl Fetcher {
    pub fn pool_stats(&self) -> crate::metrics::PoolMetrics {
        use std::sync::atomic::Ordering::Relaxed;
        crate::metrics::PoolMetrics {
            size: self.clients.lock().unwrap().len(),
            hits: self.pool_hits.load(Relaxed),
            misses: self.pool_misses.load(Relaxed),
        }
    }

    pub fn new(cfg: Config) -> Self {
        let tor = match &cfg.tor_socks5h {
            None => TorState::Disabled,
            Some(a) if tor_proxy_valid(a) => TorState::Enabled(a.clone()),
            Some(_) => TorState::Invalid,
        };
        Self {
            sem: std::sync::Arc::new(tokio::sync::Semaphore::new(8)),
            tor_sem: std::sync::Arc::new(tokio::sync::Semaphore::new(4)),
            tor_client: Mutex::new(None),
            tor,
            cfg,
            robots_cache: Mutex::new(HashMap::new()),
            clients: Mutex::new(HashMap::new()),
            pool_hits: std::sync::atomic::AtomicU64::new(0),
            pool_misses: std::sync::atomic::AtomicU64::new(0),
            robots_flight: std::sync::Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn validate_url(&self, url: &Url) -> Result<(), String> {
        if url.as_str().chars().count() > self.cfg.max_url_chars {
            return Err(format!(
                "refused URL over {} characters (hard limit)",
                self.cfg.max_url_chars
            ));
        }
        match url.scheme() {
            "http" | "https" => {}
            s => return Err(format!("refused scheme '{s}' (only http/https allowed)")),
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err("refused URL with embedded credentials".into());
        }
        let Some(host) = url.host_str() else {
            return Err("refused URL without a host".into());
        };
        if let Ok(ip) = host.parse::<IpAddr>() {
            if !self.cfg.allow_private_addrs && is_blocked_ip(ip) {
                return Err(format!("refused non-public address {ip}"));
            }
        }
        Ok(())
    }

    async fn resolve_and_pin(
        &self,
        url: &Url,
        deadline: std::time::Instant,
    ) -> Result<(String, SocketAddr), String> {
        let host = url.host_str().ok_or("missing host")?.to_string();
        let port = url
            .port()
            .unwrap_or(if url.scheme() == "https" { 443 } else { 80 });
        if let Ok(ip) = host.parse::<IpAddr>() {
            if !self.cfg.allow_private_addrs && is_blocked_ip(ip) {
                return Err(format!("refused non-public address {ip}"));
            }
            return Ok((host, SocketAddr::new(ip, port)));
        }
        let lookup_host = if host.contains(':') {
            format!("[{host}]:{port}")
        } else {
            format!("{host}:{port}")
        };
        // DNS is inside the caller's deadline: min(5s, remaining).
        let dns_budget = Duration::from_secs(5)
            .min(deadline.saturating_duration_since(std::time::Instant::now()));
        if dns_budget.is_zero() {
            return Err("upstream timeout (deadline exceeded before DNS)".into());
        }
        let lookup = tokio::time::timeout(dns_budget, tokio::net::lookup_host(&lookup_host)).await;
        let addrs: Vec<SocketAddr> = match lookup {
            Ok(Ok(it)) => it.collect(),
            Ok(Err(e)) => return Err(format!("DNS lookup failed for {host}: {e}")),
            Err(_) => return Err(format!("DNS lookup timed out for {host}")),
        };
        if addrs.is_empty() {
            return Err(format!("DNS returned no addresses for {host}"));
        }
        if !self.cfg.allow_private_addrs {
            for a in &addrs {
                if is_blocked_ip(a.ip()) {
                    return Err(format!(
                        "refused: {host} resolves to non-public address {}",
                        a.ip()
                    ));
                }
            }
        }
        Ok((host, addrs[0]))
    }

    /// Pooled client for a pinned (host, addr). Pooling preserves the SSRF
    /// pin (`resolve(host, addr)` is bound at build) while reusing
    /// connections across fetches to the same validated origin. Per-request
    /// timeouts override the build-time default.
    fn pooled_client(&self, host: &str, addr: SocketAddr) -> Result<reqwest::Client, String> {
        let key = (host.to_string(), addr);
        {
            let pool = self.clients.lock().unwrap();
            if let Some(c) = pool.get(&key) {
                self.pool_hits
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                return Ok(c.clone());
            }
        }
        self.pool_misses
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(self.cfg.fetch_timeout_secs))
            .connect_timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .gzip(true)
            .resolve(host, addr)
            .build()
            .map_err(|_| "http client build failed".to_string())?;
        let mut pool = self.clients.lock().unwrap();
        if pool.len() >= 64 && !pool.contains_key(&key) {
            pool.clear();
        }
        // entry API: a concurrent builder's client wins; discard ours.
        Ok(pool.entry(key).or_insert(client).clone())
    }

    /// "disabled" | "enabled" | "invalid" — for doctor/reporting.
    pub fn tor_status(&self) -> &'static str {
        match &self.tor {
            TorState::Disabled => "disabled",
            TorState::Enabled(_) => "enabled",
            TorState::Invalid => "invalid",
        }
    }

    fn tor_enabled(&self) -> bool {
        matches!(self.tor, TorState::Enabled(_))
    }

    /// The one proxied client for Tor mode. `Proxy::all` covers http+https
    /// and (per reqwest semantics) an explicit proxy disables the system
    /// env-proxy matcher; `.no_proxy()` is deliberately NEVER called here
    /// (it would disable our proxy too and fall back DIRECT — the exact
    /// fail-open this mode exists to prevent). No `resolve()` pinning:
    /// remote resolution is the point of socks5h.
    fn tor_client(&self) -> Result<reqwest::Client, String> {
        let mut slot = self.tor_client.lock().unwrap();
        if let Some(c) = slot.as_ref() {
            return Ok(c.clone());
        }
        let TorState::Enabled(addr) = &self.tor else {
            return Err("tor not enabled".into());
        };
        let proxy = reqwest::Proxy::all(addr.as_str())
            .map_err(|_| "tor proxy misconfigured".to_string())?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(self.cfg.fetch_timeout_secs))
            .connect_timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .proxy(proxy)
            .gzip(true)
            .build()
            .map_err(|_| "http client build failed".to_string())?;
        *slot = Some(client.clone());
        Ok(client)
    }

    /// Raw fetch with all SSRF/redirect/size guards, no robots check.
    pub async fn fetch_raw(&self, raw_url: &str, max_bytes: usize) -> Result<Fetched, String> {
        self.fetch_inner(raw_url, max_bytes, false, None, None, false)
            .await
    }

    /// Fetch with guards; when `enforce_robots` is set, robots policy is
    /// checked on the initial URL and on EVERY redirect hop. One overall
    /// deadline spans DNS, robots fetches, all redirect hops and the body
    /// read (robots fetches receive a slice of the SAME deadline, never a
    /// fresh one). A semaphore permit is held only around each hop's
    /// request+body (robots checks happen before acquiring, so nested
    /// robots fetches cannot deadlock the pool).
    async fn fetch_inner(
        &self,
        raw_url: &str,
        max_bytes: usize,
        enforce_robots: bool,
        deadline_override: Option<std::time::Instant>,
        validators: Option<&FetchValidators>,
        head_only: bool,
    ) -> Result<Fetched, String> {
        // Tor fail-closed (ADR-0015): a misconfigured proxy refuses every
        // fetch before any network activity; never fall back to direct.
        if matches!(self.tor, TorState::Invalid) {
            return Err(
                "tor proxy misconfigured (SEARCHSPOOL_TOR_SOCKS5H must be socks5h://127.0.0.1:<port>)"
                    .into(),
            );
        }
        let mut current = Url::parse(raw_url).map_err(|e| format!("invalid URL: {e}"))?;
        let mut prev_scheme = String::new();
        let deadline = deadline_override.unwrap_or_else(|| {
            std::time::Instant::now() + Duration::from_secs(self.cfg.fetch_timeout_secs)
        });
        for hop in 0..=self.cfg.max_redirects {
            self.validate_url(&current)?;
            if prev_scheme == "https" && current.scheme() == "http" {
                return Err("refused https\u{2192}http downgrade redirect".into());
            }
            if enforce_robots {
                match self.robots_decision(&current, deadline).await {
                    RobotsDecision::Allowed => {}
                    RobotsDecision::Disallowed => {
                        return Err(
                            "blocked by site robots.txt (set SEARCHSPOOL_RESPECT_ROBOTS=0 to override)"
                                .into(),
                        );
                    }
                    // Fail closed for this call, but with a distinct
                    // transient-error message so stale-if-error can tell
                    // "origin down" from "origin said no" (ADR-0014).
                    RobotsDecision::Unreachable => {
                        return Err("robots.txt unreachable (origin may be down)".into());
                    }
                }
            }
            if std::time::Instant::now() >= deadline {
                return Err("upstream timeout (overall fetch deadline)".into());
            }
            // Tor mode: NO local DNS resolution or pinning (that would
            // leak the target hostname locally and cannot work for
            // .onion); the hostname goes to the SOCKS5H proxy resolver.
            // Literal-IP validation already ran in validate_url above.
            // Clearnet mode: full resolve-all + pin SSRF checks.
            let client = if self.tor_enabled() {
                self.tor_client()?
            } else {
                let (host, addr) = self.resolve_and_pin(&current, deadline).await?;
                self.pooled_client(&host, addr)?
            };
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                return Err("upstream timeout (overall fetch deadline)".into());
            }
            // Bounded queue wait for a fetch slot (backpressure); Tor
            // fetches draw from their own smaller semaphore.
            let sem = if self.tor_enabled() {
                self.tor_sem.clone()
            } else {
                self.sem.clone()
            };
            let _permit = tokio::time::timeout(
                Duration::from_secs(self.cfg.queue_timeout_secs).min(remaining),
                sem.acquire_owned(),
            )
            .await
            .map_err(|_| "fetch queue full (backpressure): retry shortly".to_string())?
            .map_err(|_| "fetch gate closed".to_string())?;
            let mut req = (if head_only {
                client.head(current.clone())
            } else {
                client.get(current.clone())
            })
            .timeout(remaining)
            .header(reqwest::header::USER_AGENT, self.cfg.user_agent.clone())
            .header(
                reqwest::header::ACCEPT,
                "text/html,application/xhtml+xml,text/plain,application/json;q=0.9",
            );
            if let Some(v) = validators {
                let hop_matches = v
                    .expected_canonical
                    .as_deref()
                    .map(|exp| crate::urlutil::fetch_key(current.as_str()) == exp)
                    .unwrap_or(false); // no expected canonical: never send validators
                if hop_matches {
                    if let Some(et) = &v.etag {
                        if !et.is_empty() {
                            req = req.header(reqwest::header::IF_NONE_MATCH, et.clone());
                        }
                    }
                    if let Some(lm) = &v.last_modified {
                        if !lm.is_empty() {
                            req = req.header(reqwest::header::IF_MODIFIED_SINCE, lm.clone());
                        }
                    }
                }
            }
            let resp = req.send().await.map_err(|e| {
                if e.is_timeout() {
                    "upstream timeout".to_string()
                } else {
                    "upstream request failed".to_string()
                }
            })?;
            let status = resp.status();
            // Conditional GET hit: cached copy is still valid.
            if status == reqwest::StatusCode::NOT_MODIFIED {
                let etag = header_opt(&resp, reqwest::header::ETAG);
                let last_modified = header_opt(&resp, reqwest::header::LAST_MODIFIED);
                let cache_control = header_opt(&resp, reqwest::header::CACHE_CONTROL);
                let vary = header_opt(&resp, reqwest::header::VARY);
                let mut f = Fetched::new(
                    current.to_string(),
                    Vec::new(),
                    String::new(),
                    false,
                    etag,
                    last_modified,
                    cache_control,
                    vary,
                );
                f.not_modified = true;
                return Ok(f);
            }
            if status.is_redirection() {
                if hop == self.cfg.max_redirects {
                    return Err("too many redirects".into());
                }
                let loc = resp
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .ok_or("redirect without Location")?
                    .to_string();
                prev_scheme = current.scheme().to_string();
                current = current
                    .join(&loc)
                    .map_err(|e| format!("bad redirect Location: {e}"))?;
                continue;
            }
            if !status.is_success() {
                return Err(format!("upstream HTTP {}", status.as_u16()));
            }
            let etag = header_opt(&resp, reqwest::header::ETAG);
            let last_modified = header_opt(&resp, reqwest::header::LAST_MODIFIED);
            let cache_control = header_opt(&resp, reqwest::header::CACHE_CONTROL);
            let vary = header_opt(&resp, reqwest::header::VARY);
            let ctype = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
            // Declared-length pre-check (skipped for HEAD resolution: a
            // HEAD response's Content-Length describes the GET body that
            // we deliberately do not transfer — round-2 HIGH).
            if !head_only {
                if let Some(len) = resp.content_length() {
                    if len > max_bytes as u64 {
                        return Err("response too large (declared length over cap)".into());
                    }
                }
            }
            if head_only {
                return Ok(Fetched::new(
                    current.to_string(),
                    Vec::new(),
                    ctype,
                    false,
                    etag,
                    last_modified,
                    cache_control,
                    vary,
                ));
            }
            let mut body: Vec<u8> = Vec::new();
            let mut resp = resp;
            while let Some(chunk) = resp
                .chunk()
                .await
                .map_err(|_| "upstream body read failed".to_string())?
            {
                if std::time::Instant::now() >= deadline {
                    return Err("upstream timeout (overall fetch deadline)".into());
                }
                if body.len() + chunk.len() > max_bytes {
                    return Err("response too large (over cap)".into());
                }
                body.extend_from_slice(&chunk);
            }
            let ctype_l = ctype.to_ascii_lowercase();
            let is_html = ctype_l.contains("text/html") || ctype_l.contains("application/xhtml");
            let ok_text = is_html
                || ctype_l.contains("text/plain")
                || ctype_l.contains("text/markdown")
                || ctype_l.contains("application/json")
                // YAML specs (OpenAPI) are plain text; still size-capped
                // and served as untrusted data like any other text type.
                || ctype_l.contains("text/yaml")
                || ctype_l.contains("application/yaml")
                || ctype_l.contains("application/x-yaml")
                // PDF: bytes pass through untouched (extractor handles
                // streams); still decoded-size capped like everything.
                || ctype_l.contains("application/pdf")
                // XML text (sitemaps for docs discovery, Atom/RSS):
                // still size-capped and served as untrusted data.
                || ctype_l.contains("application/xml")
                || ctype_l.contains("text/xml");
            if !ok_text && !ctype.is_empty() {
                return Err(format!(
                    "unsupported content type: {}",
                    ctype.split(';').next().unwrap_or("")
                ));
            }
            return Ok(Fetched::new(
                current.to_string(),
                body,
                ctype,
                is_html,
                etag,
                last_modified,
                cache_control,
                vary,
            ));
        }
        Err("too many redirects".into())
    }

    async fn robots_decision(&self, url: &Url, deadline: std::time::Instant) -> RobotsDecision {
        if !self.cfg.respect_robots {
            return RobotsDecision::Allowed;
        }
        let host = url.host_str().unwrap_or("");
        let host_fmt = if host.contains(':') && !host.starts_with('[') {
            format!("[{host}]")
        } else {
            host.to_string()
        };
        let origin = format!(
            "{}://{}:{}",
            url.scheme(),
            host_fmt,
            url.port()
                .unwrap_or(if url.scheme() == "https" { 443 } else { 80 })
        );
        {
            let mut cache = self.robots_cache.lock().unwrap();
            if let Some((rules, fetched_at, ttl)) = cache.get(&origin) {
                if fetched_at.elapsed() < Duration::from_secs(*ttl) {
                    return decision_for(rules, url.path());
                }
                cache.remove(&origin);
            }
        }
        // Singleflight per origin: concurrent checks share ONE robots fetch.
        let (cell, leader) = {
            let mut flight = self.robots_flight.lock().unwrap();
            if let Some(c) = flight.get(&origin) {
                (c.clone(), false)
            } else {
                let c = std::sync::Arc::new(RobotsCell::new());
                flight.insert(origin.clone(), c.clone());
                (c, true)
            }
        };
        if !leader {
            let remain = deadline.saturating_duration_since(std::time::Instant::now());
            return match tokio::time::timeout(remain, cell.wait()).await {
                Ok(rules) => decision_for(&rules, url.path()),
                // Leader wedged past our deadline: fail open (documented PoC
                // robots policy) rather than hang the caller.
                Err(_) => RobotsDecision::Allowed,
            };
        }
        // Guard created BEFORE the cache recheck: every leader exit path
        // must finish/remove the cell, or the origin wedges forever
        // (review HIGH-R2-1 — returning here previously leaked the cell).
        let guard = RobotsGuard {
            map: Some(self.robots_flight.clone()),
            key: Some(origin.clone()),
            cell: cell.clone(),
            finished: false,
        };
        // Re-check cache as leader (LOW-7 race window).
        {
            let cache = self.robots_cache.lock().unwrap();
            if let Some((rules, fetched_at, ttl)) = cache.get(&origin) {
                if fetched_at.elapsed() < Duration::from_secs(*ttl) {
                    let decision = decision_for(rules, url.path());
                    let rules = rules.clone();
                    drop(cache);
                    guard.finish(rules);
                    return decision;
                }
            }
        }
        // Fetch robots.txt through the same SSRF-safe path (capped 512 KiB),
        // bounded by min(parent deadline, 5s). Success-only enforcement
        // (fail-open on fetch failure) is the documented PoC deviation
        // from RFC 9309 (ADR-0006) — the deadline, unlike before, is the
        // CALLER's, so nested fetches cannot extend it.
        let robots_url = format!("{origin}/robots.txt");
        let robots_deadline = deadline.min(std::time::Instant::now() + Duration::from_secs(5));
        // RFC 9309 outcome mapping (see robots_outcome): definitive
        // outcomes are cached with their TTL; unreachable (transport
        // errors) assumes complete disallow for THIS call only, uncached.
        let res = Box::pin(self.fetch_inner(
            &robots_url,
            512 * 1024,
            false,
            Some(robots_deadline),
            None,
            false,
        ))
        .await;
        let (parsed, ttl) = robots_outcome(&res);
        let decision = decision_for(&parsed, url.path());
        if let Some(ttl_secs) = ttl {
            let mut cache = self.robots_cache.lock().unwrap();
            if cache.len() >= 256 {
                cache.clear();
            }
            cache.insert(
                origin,
                (parsed.clone(), std::time::Instant::now(), ttl_secs),
            );
        }
        guard.finish(parsed);
        decision
    }

    /// Re-validate a (possibly cached) URL against CURRENT policy before
    /// serving cached bytes: scheme/length/literal-IP validation, full
    /// DNS re-resolution refusing any non-public answer, and robots policy.
    /// (Hostnames are re-resolved here — unlike a_by-name cache lookup —
    /// so a DB written under laxer config cannot bypass today's guards.)
    pub async fn check_allowed(&self, url: &Url) -> Result<(), String> {
        self.check_allowed_until(url, std::time::Instant::now() + Duration::from_secs(10))
            .await
    }

    pub async fn check_allowed_until(
        &self,
        url: &Url,
        deadline: std::time::Instant,
    ) -> Result<(), String> {
        // Tor fail-closed + no-local-DNS (ADR-0015, review blocker):
        // invalid Tor config refuses before anything; enabled Tor skips
        // local resolution entirely (literal validation + robots only) —
        // resolving here would leak the hostname/.onion label locally
        // and make fresh .onion cache hits unservable.
        if matches!(self.tor, TorState::Invalid) {
            return Err(
                "tor proxy misconfigured (SEARCHSPOOL_TOR_SOCKS5H must be socks5h://127.0.0.1:<port>)"
                    .into(),
            );
        }
        self.validate_url(url)?;
        if !self.tor_enabled() {
            let _ = self.resolve_and_pin(url, deadline).await?;
        }
        match self.robots_decision(url, deadline).await {
            RobotsDecision::Allowed => {}
            RobotsDecision::Disallowed => {
                return Err(
                    "blocked by site robots.txt (set SEARCHSPOOL_RESPECT_ROBOTS=0 to override)"
                        .into(),
                );
            }
            RobotsDecision::Unreachable => {
                return Err("robots.txt unreachable (origin may be down)".into());
            }
        }
        Ok(())
    }

    pub async fn fetch_url(&self, raw_url: &str) -> Result<Fetched, String> {
        let url = Url::parse(raw_url).map_err(|e| format!("invalid URL: {e}"))?;
        self.validate_url(&url)?;
        self.fetch_inner(raw_url, self.cfg.max_page_bytes, true, None, None, false)
            .await
    }

    /// Fetch with conditional validators (ETag / Last-Modified) for cached
    /// revalidation: a 304 returns `Fetched { not_modified: true, .. }`.
    /// Resolve a URL to its final destination via HEAD through the same
    /// SSRF-guarded redirect loop (used by golden evaluation; no robots
    /// enforcement — resolution only, no content is consumed).
    pub async fn resolve_final_url(&self, raw_url: &str) -> Result<String, String> {
        let url = Url::parse(raw_url).map_err(|e| format!("invalid URL: {e}"))?;
        self.validate_url(&url)?;
        let f = self
            .fetch_inner(raw_url, 0, false, None, None, true)
            .await?;
        Ok(f.final_url)
    }

    pub async fn fetch_url_cond(
        &self,
        raw_url: &str,
        validators: Option<&FetchValidators>,
    ) -> Result<Fetched, String> {
        let url = Url::parse(raw_url).map_err(|e| format!("invalid URL: {e}"))?;
        self.validate_url(&url)?;
        self.fetch_inner(
            raw_url,
            self.cfg.max_page_bytes,
            true,
            None,
            validators,
            false,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocked_ip_table() {
        for s in [
            "127.0.0.1",
            "10.0.0.5",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.1.1",
            "0.0.0.0",
            "224.0.0.1",
            "198.18.0.1",
            "192.0.2.1",
            "::1",
            "fe80::1",
            "fd00::1",
            "2001:db8::1",
        ] {
            assert!(is_blocked_ip(s.parse().unwrap()), "{s} must be blocked");
        }
        for s in [
            "8.8.8.8",
            "93.184.216.34",
            "2606:2800:220:1:248:1893:25c8:1946",
        ] {
            assert!(!is_blocked_ip(s.parse().unwrap()), "{s} must be allowed");
        }
        assert!(
            is_blocked_ip("::ffff:127.0.0.1".parse().unwrap()),
            "v4-mapped loopback"
        );
        assert!(is_blocked_ip("::ffff:10.0.0.1".parse().unwrap()));
    }
    #[test]
    fn tor_proxy_validation_rules() {
        assert!(tor_proxy_valid("socks5h://127.0.0.1:9050"));
        assert!(tor_proxy_valid("socks5h://[::1]:9050"));
        // Local-DNS scheme rejected (leaks hostnames).
        assert!(!tor_proxy_valid("socks5://127.0.0.1:9050"));
        // Hostnames would themselves need local resolution: rejected.
        assert!(!tor_proxy_valid("socks5h://localhost:9050"));
        assert!(!tor_proxy_valid("socks5h://tor-proxy.internal:9050"));
        // Non-loopback rejected.
        assert!(!tor_proxy_valid("socks5h://192.168.1.5:9050"));
        assert!(!tor_proxy_valid("socks5h://8.8.8.8:9050"));
        // Port required, credentials forbidden, garbage rejected.
        assert!(!tor_proxy_valid("socks5h://127.0.0.1"));
        assert!(!tor_proxy_valid("socks5h://user:pass@127.0.0.1:9050"));
        assert!(!tor_proxy_valid("not a url"));
        assert!(!tor_proxy_valid("http://127.0.0.1:9050"));
    }
    #[test]
    fn cache_control_directives_parsed() {
        let f = |cc: Option<&str>| {
            Fetched::new(
                "https://e.example/".into(),
                vec![],
                "text/html".into(),
                true,
                None,
                None,
                cc.map(|s| s.to_string()),
                None,
            )
        };
        let x = f(Some("max-age=60, must-revalidate"));
        assert!(x.cache_must_revalidate());
        assert!(!x.cache_no_cache() && !x.cache_do_not_store());
        assert_eq!(x.cache_max_age(), Some(60));
        assert!(f(Some("proxy-revalidate")).cache_must_revalidate());
        assert!(f(Some("no-cache")).cache_no_cache());
        assert!(!f(Some("no-cache=Set-Cookie")).cache_must_revalidate());
        assert!(f(Some("no-cache=Set-Cookie")).cache_no_cache());
        assert!(f(Some("private, max-age=3600")).cache_private());
        assert!(f(Some("private")).cache_do_not_store());
        assert!(f(Some("no-store")).cache_do_not_store());
        // s-maxage wins over max-age for shared caches.
        assert_eq!(f(Some("max-age=60, s-maxage=5")).cache_max_age(), Some(5));
        assert_eq!(f(Some("s-maxage=7")).cache_max_age(), Some(7));
        // s-maxage implies proxy-revalidate for shared caches.
        assert!(f(Some("s-maxage=7")).cache_must_revalidate());
        // Case/space insensitivity; absent header -> none of the flags.
        assert!(f(Some(" Must-Revalidate , MAX-AGE=3")).cache_must_revalidate());
        let n = f(None);
        assert!(!n.cache_must_revalidate() && !n.cache_do_not_store());
        assert_eq!(n.cache_max_age(), None);
    }

    #[test]
    fn robots_outcome_rfc_mapping() {
        let ok = |txt: &str| {
            Ok(Fetched::new(
                "https://e.example/robots.txt".into(),
                txt.as_bytes().to_vec(),
                "text/plain".into(),
                false,
                None,
                None,
                None,
                None,
            ))
        };
        // 200 parsed + cached 1h
        let (rules, ttl) = robots_outcome(&ok("User-agent: *\nDisallow: /x\n"));
        assert_eq!(ttl, Some(3600));
        assert!(!rules.is_allowed("/x"));
        // 404 definitive allow-all, cached
        let (rules, ttl) = robots_outcome(&Err("upstream HTTP 404".to_string()));
        assert_eq!(ttl, Some(3600));
        assert!(rules.is_allowed("/anything"));
        // Other 4xx (incl 401/403): RFC 9309 unavailable -> allow-all, cached
        let (rules, ttl) = robots_outcome(&Err("upstream HTTP 403".to_string()));
        assert_eq!(ttl, Some(3600));
        assert!(rules.is_allowed("/anything"));
        // 429 transient: allow now, NOT cached
        let (rules, ttl) = robots_outcome(&Err("upstream HTTP 429".to_string()));
        assert_eq!(ttl, None);
        assert!(rules.is_allowed("/anything"));
        // 5xx unreachable: complete disallow, short cache
        let (rules, ttl) = robots_outcome(&Err("upstream HTTP 503".to_string()));
        assert_eq!(ttl, Some(300));
        assert!(!rules.is_allowed("/anything"));
        // Network/timeout unreachable: complete disallow, never cached,
        // but flagged unreachable (transient) vs explicit disallow.
        let (rules, ttl) = robots_outcome(&Err("upstream timeout".to_string()));
        assert_eq!(ttl, None);
        assert!(!rules.is_allowed("/anything"));
        assert!(rules.unreachable);
        assert_eq!(
            decision_for(&rules, "/anything"),
            RobotsDecision::Unreachable
        );
        // 5xx is a cached complete-disallow, NOT transient-unreachable.
        let (rules5, _) = robots_outcome(&Err("upstream HTTP 503".to_string()));
        assert!(!rules5.unreachable);
        assert_eq!(
            decision_for(&rules5, "/anything"),
            RobotsDecision::Disallowed
        );
        // Explicit Disallow: rule is Disallowed, never Unreachable.
        let (rulesd, _) = robots_outcome(&ok("User-agent: *\nDisallow: /\n"));
        assert_eq!(decision_for(&rulesd, "/x"), RobotsDecision::Disallowed);
        // Non-transport robots-fetch failures are Disallowed, never
        // Unreachable (review H2): oversize, unsupported type, and
        // DNS-rebinding refusals must not enable stale-if-error.
        for e in [
            "response too large (over cap)",
            "unsupported content type: application/octet-stream",
            "refused: example.com resolves to non-public address 127.0.0.1",
            "too many redirects",
            "refused https\u{2192}http downgrade redirect",
        ] {
            let (r, _) = robots_outcome(&Err(e.to_string()));
            assert!(!r.unreachable, "must not be unreachable: {e}");
            assert_eq!(decision_for(&r, "/x"), RobotsDecision::Disallowed);
        }
        // Genuine transport classes stay Unreachable.
        for e in [
            "DNS lookup failed for example.com: io error",
            "upstream request failed",
            "upstream body read failed",
        ] {
            let (r, _) = robots_outcome(&Err(e.to_string()));
            assert!(r.unreachable, "must be unreachable: {e}");
        }
    }

    #[test]
    fn robots_longest_match() {
        let r = parse_robots("User-agent: *\nDisallow: /private/\nAllow: /private/public.html\n");
        assert!(!r.is_allowed("/private/secret"));
        assert!(r.is_allowed("/private/public.html"));
        assert!(r.is_allowed("/index.html"));
        let r2 = parse_robots("User-agent: *\nDisallow: /*.pdf$\n");
        assert!(!r2.is_allowed("/doc.pdf"));
        assert!(r2.is_allowed("/doc.pdfx"));
        assert!(r2.is_allowed("/doc.txt"));
    }

    #[test]
    fn decode_shift_jis_japanese() {
        let jp = "こんにちは世界これはテストです";
        let enc = encoding_rs::Encoding::for_label(b"shift_jis").unwrap();
        let (bytes, _, _) = enc.encode(jp);
        assert_eq!(decode_body(&bytes, "text/html; charset=shift_jis"), jp);
        assert_eq!(decode_body(jp.as_bytes(), "text/html; charset=utf-8"), jp);
    }
}
