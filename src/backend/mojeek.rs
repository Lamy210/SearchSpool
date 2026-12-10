use super::{BackendError, BoxFut, SearchBackend};
use crate::model::SearchResult;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct MojeekResponse {
    #[serde(default)]
    response: MojeekBody,
}
#[derive(Debug, Deserialize, Default)]
struct MojeekBody {
    #[serde(default)]
    results: Vec<MojeekHit>,
}
#[derive(Debug, Deserialize)]
struct MojeekHit {
    #[serde(default)]
    url: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    desc: String,
    #[serde(default)]
    date: Option<String>,
}

/// Mojeek official API (keyed, independent index; off unless
/// `SEARCHSPOOL_MOJEEK_API_KEY` is set). Startup-plan terms cap result
/// caching at 1 hour: the engine hard-caps search-cache TTL at 3600s
/// for entries containing Mojeek hits and never stale-serves them
/// (review H1). Business-plan storage rights would relax this.
/// The key travels in the query string (upstream requirement); it
/// never appears in backend names, traces, or error messages (errors
/// go through the closed generic mapping).
pub struct MojeekBackend {
    client: reqwest::Client,
    api_key: String,
}

impl MojeekBackend {
    pub fn new(client: reqwest::Client, api_key: String) -> Self {
        Self { client, api_key }
    }
}

impl SearchBackend for MojeekBackend {
    fn name(&self) -> &str {
        "mojeek"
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
                .get("https://api.mojeek.com/search")
                .query(&[
                    ("q", query),
                    ("fmt", "json"),
                    ("api_key", &self.api_key),
                    ("t", &count.clamp(1, 10).to_string()),
                ])
                .header(reqwest::header::ACCEPT, "application/json")
                .send()
                .await
                .map_err(|e| super::map_reqwest_err(&e))?;
            let status = resp.status();
            if status == reqwest::StatusCode::UNAUTHORIZED
                || status == reqwest::StatusCode::FORBIDDEN
            {
                return Err(BackendError::Auth);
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
            let bytes = super::read_capped(resp, 1_000_000).await?;
            let parsed: MojeekResponse = serde_json::from_slice(&bytes)
                .map_err(|e| BackendError::Parse(format!("mojeek json: {e}")))?;
            let mut out: Vec<SearchResult> = parsed
                .response
                .results
                .into_iter()
                .filter(|h| !h.url.is_empty())
                .map(|h| {
                    let snippet: String = h.desc.chars().take(300).collect();
                    let mut r = SearchResult::new(
                        h.url.chars().take(2000).collect::<String>(),
                        h.title.chars().take(500).collect::<String>(),
                        snippet,
                        "mojeek",
                    );
                    r.published = h
                        .date
                        .filter(|d| !d.is_empty())
                        .map(|d| d.chars().take(64).collect::<String>());
                    r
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
    fn parses_mojeek_shape() {
        let v: MojeekResponse = serde_json::from_str(
            r#"{"response":{"status":"ok","results":[{"url":"https://www.rust-lang.org/","title":"Rust","desc":"Empowering everyone to build reliable software.","date":"2026-01-01"}]}}"#,
        )
        .unwrap();
        assert_eq!(v.response.results.len(), 1);
        assert!(v.response.results[0].desc.contains("reliable"));
    }
}
