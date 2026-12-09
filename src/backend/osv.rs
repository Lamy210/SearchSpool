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

fn ecosystem_hint(query: &str) -> Option<&'static str> {
    let q = query.to_lowercase();
    for (hint, eco) in [
        ("npm", "npm"),
        ("crates", "crates.io"),
        ("cargo", "crates.io"),
        ("pypi", "PyPI"),
        ("python", "PyPI"),
        ("hex", "Hex"),
    ] {
        if q.split(|c: char| !c.is_alphanumeric()).any(|t| t == hint) {
            return Some(eco);
        }
    }
    None
}

fn package_name(query: &str, eco: &str) -> Option<String> {
    let eco_words = ["npm", "crates", "cargo", "pypi", "python", "hex"];
    for tok in query.split_whitespace() {
        if eco_words.contains(&tok.to_ascii_lowercase().as_str()) {
            continue;
        }
        let name: String = tok
            .chars()
            .take_while(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
            .collect();
        if name.len() >= 2 && crate::rank::query_version(tok).is_none() {
            let _ = eco;
            return Some(name);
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
                    retry_after_secs: ra.and_then(|v| v.trim().parse().ok()),
                });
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
