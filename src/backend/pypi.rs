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
    name: Option<String>,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    project_url: Option<String>,
    #[serde(default)]
    home_page: Option<String>,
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
    const STOP: &[&str] = &[
        "the", "a", "an", "for", "in", "of", "python", "library", "package", "http", "client",
    ];
    for raw in query.split_whitespace() {
        let tok =
            raw.trim_matches(|c: char| !(c.is_alphanumeric() || c == '@' || c == '.' || c == '-'));
        if tok.is_empty() || STOP.contains(&tok.to_ascii_lowercase().as_str()) {
            continue;
        }
        if crate::rank::query_version(tok).is_some() {
            continue;
        }
        let name: String = tok
            .chars()
            .take_while(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
            .collect();
        if name.trim_matches('.').len() >= 2
            && name
                .chars()
                .next()
                .map(|c| c.is_alphanumeric())
                .unwrap_or(false)
        {
            return Some(name.trim_matches('.').to_string());
        }
    }
    None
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
                    retry_after_secs: ra.and_then(|v| super::parse_retry_after(&v)),
                });
            }
            if !status.is_success() {
                return Err(super::status_error(status, None));
            }
            let bytes = super::read_capped(resp, 8_000_000).await?; // unversioned JSON includes all releases; parse is info-field selective
            let parsed: PypiResponse = serde_json::from_slice(&bytes)
                .map_err(|e| BackendError::Parse(format!("pypi json: {e}")))?;
            let info = parsed.info;
            let pname = info
                .name
                .clone()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| name.clone());
            let url = info
                .project_url
                .clone()
                .filter(|s| !s.is_empty())
                .or_else(|| info.home_page.clone().filter(|s| !s.is_empty()))
                .unwrap_or_else(|| format!("https://pypi.org/project/{pname}/"));
            let summary = info.summary.clone().unwrap_or_default();
            let snippet = match &info.version {
                Some(v) if !v.is_empty() => format!("{summary} (v{v})"),
                _ => summary,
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
        assert_eq!(v.info.name.as_deref(), Some("requests"));
        assert_eq!(
            package_name_from_query("requests http client").as_deref(),
            Some("requests")
        );
        assert_eq!(package_name_from_query("x"), None);
    }
}
