use super::{BackendError, BoxFut, SearchBackend};
use crate::model::SearchResult;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct CratesResponse {
    #[serde(default)]
    crates: Vec<CrateHit>,
}
#[derive(Debug, Deserialize)]
struct CrateHit {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    max_version: String,
    #[serde(default)]
    description: Option<String>,
}

/// crates.io official API search. Used only for `packages` category deep
/// searches. Requires a descriptive User-Agent per crates.io policy.
pub struct CratesBackend {
    client: reqwest::Client,
}

impl CratesBackend {
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }
}

impl SearchBackend for CratesBackend {
    fn name(&self) -> &str {
        "crates-api"
    }
    fn search<'a>(
        &'a self,
        query: &'a str,
        count: usize,
        _lang: &'a str,
    ) -> BoxFut<'a, Result<Vec<SearchResult>, BackendError>> {
        Box::pin(async move {
            let resp = self
                .client
                .get("https://crates.io/api/v1/crates")
                .query(&[("q", query), ("per_page", &count.to_string())])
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
            let bytes = super::read_capped(resp, 1_000_000).await?;
            let parsed: CratesResponse = serde_json::from_slice(&bytes)
                .map_err(|e| BackendError::Parse(format!("crates json: {e}")))?;
            let mut out: Vec<SearchResult> = parsed
                .crates
                .into_iter()
                .filter(|h| !h.id.is_empty())
                .map(|h| {
                    let snippet = match (h.description.as_deref(), h.max_version.is_empty()) {
                        (Some(d), false) => format!("{d} (v{})", h.max_version),
                        (Some(d), true) => d.to_string(),
                        (None, false) => format!("v{}", h.max_version),
                        (None, true) => String::new(),
                    };
                    SearchResult::new(
                        format!("https://crates.io/crates/{}", h.id),
                        if h.name.is_empty() { h.id } else { h.name },
                        snippet,
                        "crates-api",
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
    fn parses_crates_shape() {
        let v: CratesResponse = serde_json::from_str(
            r#"{"crates":[{"id":"tokio","name":"tokio","max_version":"1.75.0","description":"A runtime"}]}"#,
        )
        .unwrap();
        assert_eq!(v.crates[0].max_version, "1.75.0");
    }
}
