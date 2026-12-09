use super::{BackendError, BoxFut, SearchBackend};
use crate::model::SearchResult;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize)]
struct OsvPackage {
    name: String,
    ecosystem: String,
}
#[derive(Debug, Serialize)]
struct OsvRequest {
    package: OsvPackage,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<String>,
}
#[derive(Debug, Deserialize)]
struct OsvResponse {
    #[serde(default)]
    vulns: Vec<OsvVuln>,
}
#[derive(Debug, Deserialize)]
struct OsvVuln {
    #[serde(default)]
    id: String,
    #[serde(default)]
    summary: String,
}

/// OSV.dev exact package vulnerability lookup (official API, keyless).
/// OSV is NOT a free-text search engine: it answers "vulnerabilities for
/// package X (at version V) in ecosystem E". This backend fires only when
/// the query contains an ecosystem hint token (npm/crates/pypi/hex) plus
/// a package name; the version comes from the query's version pattern.
/// Used only for `packages` category deep searches.
pub struct OsvBackend {
    client: reqwest::Client,
}

impl OsvBackend {
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }
}

/// Normalized whitespace tokens: edges trimmed of punctuation (keeping
/// @scope/name structure), lowercased copies for hint matching.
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
        let low = tok.to_lowercase();
        match low.as_str() {
            "npm" => return Some("npm"),
            "crates" | "cargo" | "crates.io" => return Some("crates.io"),
            "pypi" | "python" => return Some("PyPI"),
            "hex" | "hex.pm" => return Some("Hex"),
            _ => {}
        }
    }
    None
}

fn package_name(query: &str, _eco: &str) -> Option<String> {
    const SKIP: &[&str] = &[
        "npm",
        "crates",
        "cargo",
        "crates.io",
        "pypi",
        "python",
        "hex",
        "hex.pm",
        "vulnerability",
        "vulnerabilities",
        "cve",
        "security",
        "advisory",
        "osv",
    ];
    for tok in norm_tokens(query) {
        let low = tok.to_lowercase();
        if SKIP.contains(&low.as_str()) {
            continue;
        }
        if crate::rank::query_version(&tok).is_some() {
            continue;
        }
        // Scoped npm names (@scope/name) are valid package names.
        let valid = if let Some(rest) = tok.strip_prefix('@') {
            rest.contains('/') && rest.split('/').all(|seg| !seg.is_empty())
        } else {
            tok.chars()
                .next()
                .map(|c| c.is_alphanumeric())
                .unwrap_or(false)
                && !tok.contains('/')
                && !tok.ends_with(".io")
                && !tok.ends_with(".com")
                && !tok.ends_with(".org")
        };
        if valid && tok.trim_matches('.').len() >= 2 {
            return Some(tok.trim_matches('.').to_string());
        }
    }
    None
}

impl SearchBackend for OsvBackend {
    fn name(&self) -> &str {
        "osv-api"
    }
    fn search<'a>(
        &'a self,
        query: &'a str,
        count: usize,
        _lang: &'a str,
    ) -> BoxFut<'a, Result<Vec<SearchResult>, BackendError>> {
        Box::pin(async move {
            let Some(eco) = ecosystem_hint(query) else {
                return Err(BackendError::Empty);
            };
            let Some(name) = package_name(query, eco) else {
                return Err(BackendError::Empty);
            };
            let version = crate::rank::query_version(query);
            let body = OsvRequest {
                package: OsvPackage {
                    name: name.clone(),
                    ecosystem: eco.to_string(),
                },
                version,
            };
            let resp = self
                .client
                .post("https://api.osv.dev/v1/query")
                .header(
                    reqwest::header::USER_AGENT,
                    concat!(
                        "SearchSpool/",
                        env!("CARGO_PKG_VERSION"),
                        " (+https://github.com/Lamy210/SearchSpool)"
                    ),
                )
                .json(&body)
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
            // OSV payloads can be large (details markdown): cap at 4 MiB;
            // we only read id/summary.
            let bytes = super::read_capped(resp, 4_000_000).await?;
            let parsed: OsvResponse = serde_json::from_slice(&bytes)
                .map_err(|e| BackendError::Parse(format!("osv json: {e}")))?;
            let mut out: Vec<SearchResult> = parsed
                .vulns
                .into_iter()
                .filter(|v| !v.id.is_empty())
                .map(|v| {
                    let snippet: String = v.summary.chars().take(300).collect();
                    SearchResult::new(
                        format!("https://osv.dev/vulnerability/{}", v.id),
                        v.id,
                        snippet,
                        "osv-api",
                    )
                })
                .collect();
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
    fn parses_osv_shape_and_hints() {
        let v: OsvResponse = serde_json::from_str(
            r#"{"vulns":[{"id":"GHSA-xxxx","summary":"Bad thing","details":"long markdown ignored"}]}"#,
        )
        .unwrap();
        assert_eq!(v.vulns[0].id, "GHSA-xxxx");
        assert_eq!(
            ecosystem_hint("tokio crates vulnerability"),
            Some("crates.io")
        );
        assert_eq!(ecosystem_hint("async runtime"), None);
        assert_eq!(
            package_name("serde crates 1.0.0", "crates.io").as_deref(),
            Some("serde")
        );
    }
}
