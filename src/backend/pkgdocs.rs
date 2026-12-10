use super::{BackendError, BoxFut, SearchBackend};
use crate::engine::TokenBucket;
use crate::model::SearchResult;
use serde::Deserialize;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Package-to-docs resolver (Packages category: deep fan-out plus
/// fast-mode fallback, change 009): given a
/// package name (and optional ecosystem hint) in the query, ask the
/// official registries' metadata endpoints for the canonical
/// documentation/homepage/repository URLs and emit them as results.
/// This keeps developer search working when general web engines
/// suspend — registry APIs stayed available throughout (change 005).
pub struct PkgDocsBackend {
    client: reqwest::Client,
    crates_bucket: Option<Arc<TokenBucket>>,
    hex_bucket: Option<Arc<TokenBucket>>,
}

impl PkgDocsBackend {
    pub fn new(client: reqwest::Client) -> Self {
        Self {
            client,
            crates_bucket: None,
            hex_bucket: None,
        }
    }
    /// Share the engine's per-host buckets for crates.io/Hex legs so
    /// combined rates respect upstream per-host policies (review H1).
    pub fn with_host_buckets(
        mut self,
        crates: Option<Arc<TokenBucket>>,
        hex: Option<Arc<TokenBucket>>,
    ) -> Self {
        self.crates_bucket = crates;
        self.hex_bucket = hex;
        self
    }
    async fn host_gate(&self, bucket: &Option<Arc<TokenBucket>>) -> bool {
        match bucket {
            None => true,
            Some(b) => b.acquire(Instant::now() + Duration::from_secs(3)).await,
        }
    }
}

const SKIP: &[&str] = &[
    "crates",
    "cargo",
    "crates.io",
    "npm",
    "pypi",
    "python",
    "hex",
    "hex.pm",
    "docs",
    "documentation",
    "official",
    "homepage",
    "doc",
    "crate",
    "package",
    "packages",
    "nodejs",
    "node.js",
    "elixir",
    "erlang",
];

fn norm_tokens(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .map(|t| {
            t.trim_matches(|c: char| {
                !(c.is_alphanumeric() || c == '@' || c == '/' || c == '-' || c == '_' || c == '.')
            })
            .to_string()
        })
        .filter(|t| !t.is_empty())
        .collect()
}

fn ecosystem_hint(query: &str) -> Option<&'static str> {
    for tok in norm_tokens(query) {
        match tok.to_ascii_lowercase().as_str() {
            "crates" | "cargo" | "crates.io" => return Some("crates"),
            "npm" | "nodejs" | "node.js" => return Some("npm"),
            "pypi" | "python" => return Some("pypi"),
            "hex" | "hex.pm" | "elixir" | "erlang" => return Some("hex"),
            _ => {}
        }
    }
    None
}

fn package_name(query: &str) -> Option<String> {
    for tok in norm_tokens(query) {
        let low = tok.to_ascii_lowercase();
        if SKIP.contains(&low.as_str()) {
            continue;
        }
        if crate::rank::query_version(&tok).is_some() {
            continue;
        }
        let valid = if let Some(rest) = tok.strip_prefix('@') {
            rest.contains('/') && rest.split('/').all(|s| !s.is_empty())
        } else {
            tok.chars()
                .next()
                .map(|c| c.is_alphanumeric())
                .unwrap_or(false)
                && !tok.contains('/')
                && !tok.ends_with(".io")
                && !tok.ends_with(".com")
                && !tok.ends_with(".org")
                && !tok.ends_with(".rs")
        };
        if valid && tok.trim_matches('.').len() >= 2 {
            return Some(tok.trim_matches('.').to_string());
        }
    }
    None
}

/// Per-ecosystem package-name allowlist (review M1): the name goes into
/// a URL path segment, so anything outside the registry's name grammar
/// (traversal, `?`, `#`, `%`, `:`...) rejects the leg instead of reaching
/// the URL parser's normalization.
fn valid_name(name: &str, eco: &str) -> bool {
    if name.contains("..") || name.len() > 214 {
        return false;
    }
    let seg_ok = |s: &str| {
        !s.is_empty()
            && s.chars()
                .next()
                .map(|c| c.is_ascii_alphanumeric())
                .unwrap_or(false)
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    };
    match eco {
        "npm" => {
            if let Some(rest) = name.strip_prefix('@') {
                let mut parts = rest.split('/');
                let (a, b) = (parts.next(), parts.next());
                parts.next().is_none()
                    && a.map(seg_ok).unwrap_or(false)
                    && b.map(|x| seg_ok(&x.to_ascii_lowercase())).unwrap_or(false)
            } else {
                seg_ok(&name.to_ascii_lowercase())
            }
        }
        _ => seg_ok(name),
    }
}

/// Synthesized versioned doc URL (review MEDIUM-2): only dotted-exact
/// versions (numeric dotted segments) are interpolated for
/// crates/npm/hex — bare majors and `1.2.x` would 404. PyPI is exempt:
/// its versioned endpoint is validated by the 404->latest fallback.
fn versioned_doc_url(eco: &str, name: &str, ver: &str) -> Option<String> {
    let dotted_exact = ver.split('.').count() >= 2
        && ver
            .split('.')
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
    if !dotted_exact {
        return None;
    }
    match eco {
        "crates" => Some(format!("https://docs.rs/{name}/{ver}")),
        "npm" => Some(format!(
            "https://www.npmjs.com/package/{}/v/{ver}",
            name.replace('/', "%2F")
        )),
        "hex" => Some(format!("https://hexdocs.pm/{name}/{ver}/")),
        _ => None,
    }
}

fn push_url(out: &mut Vec<SearchResult>, url: &str, title: String, eco: &str) {
    let u = url.trim();
    if let Ok(mut parsed) = url::Url::parse(u) {
        if (parsed.scheme() == "http" || parsed.scheme() == "https") && parsed.host_str().is_some()
        {
            // Registry metadata is package-author controlled: never emit
            // credentialed URLs, and label provenance honestly.
            let _ = parsed.set_username("");
            let _ = parsed.set_password(None);
            let clean = parsed.to_string();
            if !out.iter().any(|r| r.url == clean) {
                out.push(SearchResult::new(
                    clean,
                    title,
                    format!("{eco} package metadata (registry link)"),
                    "pkg-docs",
                ));
            }
        }
    }
}

fn clean_repo_url(u: &str) -> String {
    u.strip_prefix("git+")
        .unwrap_or(u)
        .trim_end_matches(".git")
        .to_string()
}

#[derive(Debug, Deserialize)]
struct CratesDetail {
    #[serde(default, rename = "crate")]
    krate: CratesCrate,
}
#[derive(Debug, Deserialize, Default)]
struct CratesCrate {
    #[serde(default)]
    name: String,
    #[serde(default)]
    documentation: Option<String>,
    #[serde(default)]
    homepage: Option<String>,
    #[serde(default)]
    repository: Option<String>,
}

#[derive(Debug, Deserialize)]
struct NpmLatest {
    #[serde(default)]
    homepage: Option<String>,
    #[serde(default)]
    repository: Option<NpmRepo>,
}
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum NpmRepo {
    Obj {
        #[serde(default)]
        url: String,
    },
    Str(String),
}

impl NpmRepo {
    fn url(&self) -> &str {
        match self {
            NpmRepo::Obj { url } => url,
            NpmRepo::Str(s) => s,
        }
    }
}

#[derive(Debug, Deserialize)]
struct PypiDoc {
    #[serde(default)]
    info: PypiInfo,
}
#[derive(Debug, Deserialize, Default)]
struct PypiInfo {
    #[serde(default)]
    home_page: Option<String>,
    #[serde(default)]
    project_urls: Option<std::collections::HashMap<String, String>>,
}

#[derive(Debug, Deserialize)]
struct HexPkg {
    #[serde(default)]
    meta: HexMeta,
}
#[derive(Debug, Deserialize, Default)]
struct HexMeta {
    #[serde(default)]
    links: std::collections::HashMap<String, String>,
}

impl PkgDocsBackend {
    fn ua(&self) -> String {
        concat!(
            "SearchSpool/",
            env!("CARGO_PKG_VERSION"),
            " (+https://github.com/Lamy210/SearchSpool)"
        )
        .to_string()
    }

    async fn get_capped(&self, url: &str) -> Result<Vec<u8>, BackendError> {
        self.get_capped_max(url, 2_000_000).await
    }

    async fn get_capped_max(&self, url: &str, cap: usize) -> Result<Vec<u8>, BackendError> {
        let resp = self
            .client
            .get(url)
            .header(reqwest::header::USER_AGENT, self.ua())
            .header(reqwest::header::ACCEPT, "application/json")
            .send()
            .await
            .map_err(|e| super::map_reqwest_err(&e))?;
        let status = resp.status();
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            let ra = super::retry_after_header(&resp);
            return Err(BackendError::RateLimited {
                retry_after_secs: ra.and_then(|v| super::parse_retry_after(&v)),
            });
        }
        if status == reqwest::StatusCode::NOT_FOUND {
            return Err(BackendError::Empty);
        }
        if !status.is_success() {
            return Err(super::status_error(status, None));
        }
        super::read_capped(resp, cap).await
    }

    async fn resolve_one(
        &self,
        eco: &str,
        name: &str,
        version: Option<&str>,
        out: &mut Vec<SearchResult>,
    ) -> Result<(), BackendError> {
        if !valid_name(name, eco) {
            return Err(BackendError::Empty);
        }
        match eco {
            "crates" => {
                if !self.host_gate(&self.crates_bucket).await {
                    return Err(BackendError::Empty);
                }
                let bytes = self
                    .get_capped(&format!("https://crates.io/api/v1/crates/{name}"))
                    .await?;
                let v: CratesDetail = serde_json::from_slice(&bytes)
                    .map_err(|e| BackendError::Parse(format!("crates detail: {e}")))?;
                let nm = if v.krate.name.is_empty() {
                    name
                } else {
                    &v.krate.name
                };
                if let Some(d) = &v.krate.documentation {
                    push_url(out, d, format!("{nm} documentation"), eco);
                }
                if let Some(h) = &v.krate.homepage {
                    push_url(out, h, format!("{nm} homepage"), eco);
                }
                if let Some(r) = &v.krate.repository {
                    push_url(out, &clean_repo_url(r), format!("{nm} repository"), eco);
                }
                if let Some(ver) = version {
                    if let Some(u) = versioned_doc_url("crates", nm, ver) {
                        push_url(out, &u, format!("{nm} {ver} documentation"), eco);
                    }
                }
            }
            "npm" => {
                let enc = name.replace('/', "%2F");
                let bytes = self
                    .get_capped(&format!("https://registry.npmjs.org/{enc}/latest"))
                    .await?;
                let v: NpmLatest = serde_json::from_slice(&bytes)
                    .map_err(|e| BackendError::Parse(format!("npm latest: {e}")))?;
                if let Some(h) = &v.homepage {
                    push_url(out, h, format!("{name} homepage"), eco);
                }
                if let Some(ver) = version {
                    if let Some(u) = versioned_doc_url("npm", name, ver) {
                        push_url(out, &u, format!("{name} {ver}"), eco);
                    }
                }
                if let Some(r) = &v.repository {
                    if !r.url().is_empty() {
                        push_url(
                            out,
                            &clean_repo_url(r.url()),
                            format!("{name} repository"),
                            eco,
                        );
                    }
                }
            }
            "pypi" => {
                // PyPI JSON includes full release history: needs the
                // same 8MB cap as the pypi-api backend (review M2).
                // Version-aware: prefer the versioned metadata endpoint.
                let pypi_url = match version {
                    Some(ver) => format!("https://pypi.org/pypi/{name}/{ver}/json"),
                    None => format!("https://pypi.org/pypi/{name}/json"),
                };
                let bytes = match self.get_capped_max(&pypi_url, 8_000_000).await {
                    Ok(b) => b,
                    Err(BackendError::Empty) if version.is_some() => {
                        self.get_capped_max(
                            &format!("https://pypi.org/pypi/{name}/json"),
                            8_000_000,
                        )
                        .await?
                    }
                    Err(e) => return Err(e),
                };
                let v: PypiDoc = serde_json::from_slice(&bytes)
                    .map_err(|e| BackendError::Parse(format!("pypi json: {e}")))?;
                if let Some(pu) = &v.info.project_urls {
                    let mut keys: Vec<&String> = pu.keys().collect();
                    keys.sort();
                    for k in keys {
                        let low = k.to_ascii_lowercase();
                        let kind = if low.contains("doc") {
                            "documentation"
                        } else if low.contains("home") {
                            "homepage"
                        } else if low.contains("repo") || low.contains("source") {
                            "repository"
                        } else {
                            continue;
                        };
                        push_url(out, &pu[k], format!("{name} {kind}"), eco);
                    }
                }
                if let Some(h) = &v.info.home_page {
                    if !h.is_empty() {
                        push_url(out, h, format!("{name} homepage"), eco);
                    }
                }
            }
            "hex" => {
                if !self.host_gate(&self.hex_bucket).await {
                    return Err(BackendError::Empty);
                }
                let bytes = self
                    .get_capped(&format!("https://hex.pm/api/packages/{name}"))
                    .await?;
                let v: HexPkg = serde_json::from_slice(&bytes)
                    .map_err(|e| BackendError::Parse(format!("hex pkg: {e}")))?;
                let mut keys: Vec<&String> = v.meta.links.keys().collect();
                keys.sort();
                for k in keys {
                    let low = k.to_ascii_lowercase();
                    let kind = if low.contains("doc") {
                        "documentation"
                    } else if low.contains("home") {
                        "homepage"
                    } else if low.contains("github") || low.contains("repo") {
                        "repository"
                    } else {
                        continue;
                    };
                    push_url(out, &v.meta.links[k], format!("{name} {kind}"), eco);
                }
                if let Some(ver) = version {
                    if let Some(u) = versioned_doc_url("hex", name, ver) {
                        push_url(out, &u, format!("{name} {ver} documentation"), eco);
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

impl SearchBackend for PkgDocsBackend {
    fn name(&self) -> &str {
        "pkg-docs"
    }
    fn search<'a>(
        &'a self,
        query: &'a str,
        count: usize,
        _lang: &'a str,
    ) -> BoxFut<'a, Result<Vec<SearchResult>, BackendError>> {
        Box::pin(async move {
            let Some(name) = package_name(query) else {
                return Err(BackendError::Empty);
            };
            let ecos: Vec<&str> = match ecosystem_hint(query) {
                Some(e) => vec![e],
                None => vec!["crates", "npm", "pypi", "hex"],
            };
            let mut out: Vec<SearchResult> = Vec::new();
            let mut last_err: Option<BackendError> = None;
            let version = crate::planner::strong_version(query);
            for eco in ecos {
                match self
                    .resolve_one(eco, &name, version.as_deref(), &mut out)
                    .await
                {
                    Ok(()) => {}
                    Err(BackendError::Empty) => {
                        // A correct 404 dominates an earlier wrong-shape
                        // parse error from another registry (review M3).
                        if matches!(last_err, Some(BackendError::Parse(_))) {
                            last_err = None;
                        }
                    }
                    Err(e) => {
                        if !matches!(last_err, Some(BackendError::Parse(_)))
                            || !matches!(e, BackendError::Parse(_))
                        {
                            last_err = Some(e);
                        }
                    }
                }
                if out.len() >= count.max(1) {
                    break;
                }
            }
            out.truncate(count.max(1));
            if out.is_empty() {
                return Err(last_err.unwrap_or(BackendError::Empty));
            }
            Ok(out)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn extracts_names_and_ecosystems() {
        assert_eq!(package_name("serde crates docs"), Some("serde".into()));
        assert_eq!(
            package_name("@scope/pkg npm documentation"),
            Some("@scope/pkg".into())
        );
        assert_eq!(package_name("async runtime tutorial"), Some("async".into()));
        assert_eq!(ecosystem_hint("tokio crates"), Some("crates"));
        assert_eq!(ecosystem_hint("react npm hooks"), Some("npm"));
        assert_eq!(ecosystem_hint("serde docs"), None);
    }
    #[test]
    fn parses_registry_shapes() {
        let v: CratesDetail = serde_json::from_str(
            r#"{"crate":{"name":"serde","documentation":"https://docs.rs/serde","homepage":"https://serde.rs","repository":"https://github.com/serde-rs/serde"}}"#,
        )
        .unwrap();
        assert_eq!(
            v.krate.documentation.as_deref(),
            Some("https://docs.rs/serde")
        );
        let v: NpmLatest = serde_json::from_str(
            r#"{"homepage":"https://example.com","repository":{"url":"git+https://github.com/a/b.git"}}"#,
        )
        .unwrap();
        assert_eq!(
            clean_repo_url(v.repository.unwrap().url()),
            "https://github.com/a/b"
        );
        let v: PypiDoc = serde_json::from_str(
            r#"{"info":{"home_page":"https://example.com","project_urls":{"Documentation":"https://docs.example.com","Homepage":"https://example.com"}}}"#,
        )
        .unwrap();
        assert_eq!(v.info.project_urls.unwrap().len(), 2);
        let v: HexPkg = serde_json::from_str(
            r#"{"meta":{"links":{"GitHub":"https://github.com/a/b","Docs":"https://hexdocs.pm/b"}}}"#,
        )
        .unwrap();
        assert!(v.meta.links.contains_key("Docs"));
    }
    #[test]
    fn valid_name_allowlist_per_ecosystem() {
        assert!(valid_name("serde", "crates"));
        assert!(valid_name("my-pkg_2", "pypi"));
        assert!(!valid_name("../etc", "crates"));
        assert!(!valid_name("a/b", "crates"));
        assert!(!valid_name("a%2fb", "npm"));
        assert!(!valid_name("a?b", "pypi"));
        assert!(!valid_name("a:b", "hex"));
        assert!(!valid_name("-leading-dash", "crates"));
        assert!(valid_name("@scope/pkg-name", "npm"));
        assert!(!valid_name("@scope/", "npm"));
        assert!(!valid_name("@scope/a/b", "npm"));
        assert!(!valid_name("a..b", "crates"));
    }
    #[test]
    fn npm_repository_string_shape() {
        let v: NpmLatest = serde_json::from_str(
            r#"{"homepage":"https://example.com","repository":"https://github.com/a/b"}"#,
        )
        .unwrap();
        assert_eq!(v.repository.unwrap().url(), "https://github.com/a/b");
    }
    #[test]
    fn versioned_doc_url_requires_dotted_exact() {
        assert_eq!(
            versioned_doc_url("crates", "serde", "1.0.219").as_deref(),
            Some("https://docs.rs/serde/1.0.219")
        );
        assert_eq!(versioned_doc_url("crates", "serde", "16"), None);
        assert_eq!(
            versioned_doc_url("npm", "react", "19.1.0").as_deref(),
            Some("https://www.npmjs.com/package/react/v/19.1.0")
        );
        assert_eq!(
            versioned_doc_url("npm", "@scope/pkg", "2.0.1").as_deref(),
            Some("https://www.npmjs.com/package/@scope%2Fpkg/v/2.0.1")
        );
        assert_eq!(versioned_doc_url("hex", "ecto", "3.12.x"), None);
        assert_eq!(versioned_doc_url("pypi", "django", "5.0"), None);
    }
    #[test]
    fn push_url_rejects_non_http() {
        let mut out = Vec::new();
        push_url(&mut out, "ftp://x/y", "t".into(), "crates");
        push_url(&mut out, "javascript:alert(1)", "t".into(), "crates");
        push_url(&mut out, "https://docs.rs/serde", "t".into(), "crates");
        assert_eq!(out.len(), 1);
    }
}
