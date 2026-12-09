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

#[derive(Debug, Clone, Default)]
struct RobotsRules {
    disallow: Vec<String>,
    allow: Vec<String>,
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
pub struct Fetcher {
    cfg: Config,
    robots_cache: Mutex<HashMap<String, (RobotsRules, std::time::Instant)>>,
}

impl Fetcher {
    pub fn new(cfg: Config) -> Self {
        Self {
            cfg,
            robots_cache: Mutex::new(HashMap::new()),
        }
    }

    fn validate_url(&self, url: &Url) -> Result<(), String> {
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

    async fn resolve_and_pin(&self, url: &Url) -> Result<(String, SocketAddr), String> {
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
        let lookup = tokio::time::timeout(
            Duration::from_secs(5),
            tokio::net::lookup_host(&lookup_host),
        )
        .await;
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

    fn build_client(
        &self,
        host: &str,
        addr: SocketAddr,
        timeout: Duration,
    ) -> Result<reqwest::Client, String> {
        reqwest::Client::builder()
            .timeout(timeout)
            .connect_timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .gzip(true)
            .resolve(host, addr)
            .build()
            .map_err(|_| "http client build failed".to_string())
    }

    /// Raw fetch with all SSRF/redirect/size guards, no robots check.
    pub async fn fetch_raw(&self, raw_url: &str, max_bytes: usize) -> Result<Fetched, String> {
        self.fetch_inner(raw_url, max_bytes, false).await
    }

    /// Fetch with guards; when `enforce_robots` is set, robots policy is
    /// checked on the initial URL and on EVERY redirect hop. A single
    /// overall deadline spans all hops (each hop's client timeout is the
    /// remaining budget), so slow redirect chains cannot multiply the
    /// timeout or hold fetch permits unboundedly.
    async fn fetch_inner(
        &self,
        raw_url: &str,
        max_bytes: usize,
        enforce_robots: bool,
    ) -> Result<Fetched, String> {
        let mut current = Url::parse(raw_url).map_err(|e| format!("invalid URL: {e}"))?;
        let mut prev_scheme = String::new();
        let deadline = std::time::Instant::now() + Duration::from_secs(self.cfg.fetch_timeout_secs);
        for hop in 0..=self.cfg.max_redirects {
            self.validate_url(&current)?;
            if prev_scheme == "https" && current.scheme() == "http" {
                return Err("refused https\u{2192}http downgrade redirect".into());
            }
            if enforce_robots && !self.robots_allowed(&current).await {
                return Err(
                    "blocked by site robots.txt (set SEARCHSPOOL_RESPECT_ROBOTS=0 to override)"
                        .into(),
                );
            }
            let now = std::time::Instant::now();
            if now >= deadline {
                return Err("upstream timeout (overall fetch deadline)".into());
            }
            let remaining = deadline.duration_since(now);
            let (host, addr) = self.resolve_and_pin(&current).await?;
            let client = self.build_client(&host, addr, remaining)?;
            let resp = client
                .get(current.clone())
                .header(reqwest::header::USER_AGENT, self.cfg.user_agent.clone())
                .header(
                    reqwest::header::ACCEPT,
                    "text/html,application/xhtml+xml,text/plain,application/json;q=0.9",
                )
                .send()
                .await
                .map_err(|e| {
                    if e.is_timeout() {
                        "upstream timeout".to_string()
                    } else {
                        "upstream request failed".to_string()
                    }
                })?;
            let status = resp.status();
            if status.is_redirection() {
                if hop == self.cfg.max_redirects {
                    return Err("too many redirects".into());
                }
                let loc = resp
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .ok_or("redirect without Location")?;
                prev_scheme = current.scheme().to_string();
                current = current
                    .join(loc)
                    .map_err(|e| format!("bad redirect Location: {e}"))?;
                continue;
            }
            if !status.is_success() {
                return Err(format!("upstream HTTP {}", status.as_u16()));
            }
            let ctype = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
            if let Some(len) = resp.content_length() {
                if len > max_bytes as u64 {
                    return Err("response too large (declared length over cap)".into());
                }
            }
            let mut body: Vec<u8> = Vec::new();
            let mut resp = resp;
            while let Some(chunk) = resp
                .chunk()
                .await
                .map_err(|_| "upstream body read failed".to_string())?
            {
                if body.len() + chunk.len() > max_bytes {
                    return Err("response too large (over cap)".into());
                }
                body.extend_from_slice(&chunk);
            }
            let is_html = ctype.contains("text/html") || ctype.contains("application/xhtml");
            let ok_text = is_html
                || ctype.contains("text/plain")
                || ctype.contains("text/markdown")
                || ctype.contains("application/json");
            if !ok_text && !ctype.is_empty() {
                return Err(format!(
                    "unsupported content type: {}",
                    ctype.split(';').next().unwrap_or("")
                ));
            }
            return Ok(Fetched {
                final_url: current.to_string(),
                body,
                content_type: ctype,
                is_html,
            });
        }
        Err("too many redirects".into())
    }

    async fn robots_allowed(&self, url: &Url) -> bool {
        if !self.cfg.respect_robots {
            return true;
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
            if let Some((rules, fetched_at)) = cache.get(&origin) {
                if fetched_at.elapsed() < Duration::from_secs(3600) {
                    return rules.is_allowed(url.path());
                }
                cache.remove(&origin);
            }
        }
        // Fetch robots.txt through the same SSRF-safe path (capped 512 KiB).
        // PoC policy: only a successfully fetched (200) robots.txt is enforced.
        // Fetch failures/timeouts fail OPEN and are documented as a deviation
        // from RFC 9309 in docs/security.md (ADR-0006).
        let robots_url = format!("{origin}/robots.txt");
        // Boxed to break the fetch_inner ↔ robots_allowed future cycle.
        let parsed = match Box::pin(self.fetch_raw(&robots_url, 512 * 1024)).await {
            Ok(f) => parse_robots(&String::from_utf8_lossy(&f.body)),
            Err(_) => RobotsRules::default(),
        };
        let allowed = parsed.is_allowed(url.path());
        {
            let mut cache = self.robots_cache.lock().unwrap();
            if cache.len() >= 256 {
                cache.clear();
            }
            cache.insert(origin, (parsed, std::time::Instant::now()));
        }
        allowed
    }

    /// Re-validate a (possibly cached) URL against scheme/IP policy and
    /// robots rules. Used before serving cache hits so a DB written under
    /// laxer host config cannot bypass today's policy (review M3).
    pub async fn check_allowed(&self, url: &Url) -> Result<(), String> {
        self.validate_url(url)?;
        if !self.robots_allowed(url).await {
            return Err(
                "blocked by site robots.txt (set SEARCHSPOOL_RESPECT_ROBOTS=0 to override)".into(),
            );
        }
        Ok(())
    }

    pub async fn fetch_url(&self, raw_url: &str) -> Result<Fetched, String> {
        let url = Url::parse(raw_url).map_err(|e| format!("invalid URL: {e}"))?;
        self.validate_url(&url)?;
        self.fetch_inner(raw_url, self.cfg.max_page_bytes, true)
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
}
