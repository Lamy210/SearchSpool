use super::{BackendError, BoxFut, SearchBackend};
use crate::model::SearchResult;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct PypiResponse {
    #[serde(default)]
    info: PypiInfo,
}
#[derive(Debug, Default, Deserialize)]
struct PypiInfo {
    #[serde(default)]
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    project_url: String,
    #[serde(default)]
    home_page: String,
}

/// PyPI direct package lookup (official JSON API). PyPI has no public
/// free-text search API, so this backend resolves the first query token
/// as an exact package name and returns its metadata as one result.
/// Used only for `packages` category deep searches.
pub struct PyPiBackend {
    client: reqwest::Client,
}

impl PyPiBackend {
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }
}

/// Extract a candidate package name: first whitespace token, stripped of
/// version specifiers/extras. None when no plausible name token exists.
pub fn package_name_from_query(query: &str) -> Option<String> {
    let tok = query.split_whitespace().next()?;
    let name: String = tok
        .chars()
        .take_while(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect();
    if name.len() >= 2 {
        Some(name)
    } else {
        None
    }
}

impl SearchBackend for PyPiBackend {
    fn name(&self) -> &str {
        "pypi-api"
    }
    fn search<'a>(
        &'a self,
        query: &'a str,
        count: usize,
        _lang: &'a str,
    ) -> BoxFut<'a, Result<Vec<SearchResult>, BackendError>> {
        Box::pin(async move {
            let Some(name) = package_name_from_query(query) else {
                return Err(BackendError::Empty);
            };
            let resp = self
                .client
                .get(format!("https://pypi.org/pypi/{name}/json"))
                .header(
                    reqwest::header::USER_AGENT,
                    concat!(
                        "SearchSpool/",
                        env!("CARGO_PKG_VERSION"),
                        " (+https://github.com/Lamy210/SearchSpool)"
                    ),
                )
                .send()
                .await
                .map_err(|e| super::map_reqwest_err(&e))?;
            let status = resp.status();
            if status == reqwest::StatusCode::NOT_FOUND {
                return Err(BackendError::Empty);
            }
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                let ra = super::retry_after_header(&resp);
                return Err(BackendError::RateLimited {
                    retry_after_secs: ra.and_then(|v| v.trim().parse().ok()),
                });
            }
            if !status.is_success() {
                return Err(super::status_error(status, None));
            }
            let bytes = super::read_capped(resp, 1_000_000).await?;
            let parsed: PypiResponse = serde_json::from_slice(&bytes)
                .map_err(|e| BackendError::Parse(format!("pypi json: {e}")))?;
            let info = parsed.info;
            let pname = if info.name.is_empty() {
                name.clone()
            } else {
                info.name.clone()
            };
            let url = if !info.project_url.is_empty() {
                info.project_url.clone()
            } else if !info.home_page.is_empty() {
                info.home_page.clone()
            } else {
                format!("https://pypi.org/project/{pname}/")
            };
            let snippet = if info.version.is_empty() {
                info.summary.clone()
            } else {
                format!("{} (v{})", info.summary, info.version)
            };
            let mut out = vec![SearchResult::new(url, pname, snippet, "pypi-api")];
            out.truncate(count.max(1));
            Ok(out)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_pypi_shape_and_name_extraction() {
        let v: PypiResponse = serde_json::from_str(
            r#"{"info":{"name":"requests","version":"2.32.0","summary":"Python HTTP library","project_url":"https://pypi.org/project/requests/"}}"#,
        )
        .unwrap();
        assert_eq!(v.info.name, "requests");
        assert_eq!(
            package_name_from_query("requests http client").as_deref(),
            Some("requests")
        );
        assert_eq!(package_name_from_query("x"), None);
    }
}
