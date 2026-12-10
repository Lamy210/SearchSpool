use super::{retry_after_header, BackendError, BoxFut, SearchBackend};
use crate::model::SearchResult;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct BraveResponse {
    #[serde(default)]
    web: Option<BraveWeb>,
}
#[derive(Debug, Deserialize)]
struct BraveWeb {
    #[serde(default)]
    results: Vec<BraveHit>,
}
#[derive(Debug, Deserialize)]
struct BraveHit {
    url: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    page_age: Option<String>,
}

pub struct BraveBackend {
    client: reqwest::Client,
    api_key: String,
}

impl BraveBackend {
    pub fn new(client: reqwest::Client, api_key: String) -> Self {
        Self { client, api_key }
    }
}

impl SearchBackend for BraveBackend {
    fn name(&self) -> &str {
        "brave"
    }
    fn search<'a>(
        &'a self,
        query: &'a str,
        count: usize,
        lang: &'a str,
    ) -> BoxFut<'a, Result<Vec<SearchResult>, BackendError>> {
        Box::pin(async move {
            let mut req = self
                .client
                .get("https://api.search.brave.com/res/v1/web/search")
                .query(&[("q", query), ("count", &count.to_string())]);
            if !lang.is_empty() {
                req = req.query(&[("search_lang", lang)]);
            }
            let resp = req
                .header("X-Subscription-Token", &self.api_key)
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
                let ra = retry_after_header(&resp);
                return Err(BackendError::RateLimited {
                    retry_after_secs: ra.and_then(|v| super::parse_retry_after(&v)),
                });
            }
            if !status.is_success() {
                return Err(super::status_error(status, None));
            }
            let bytes = super::read_capped(resp, 1_000_000).await?;
            let parsed: BraveResponse = serde_json::from_slice(&bytes)
                .map_err(|e| BackendError::Parse(format!("brave json: {e}")))?;
            let mut out: Vec<SearchResult> = parsed
                .web
                .map(|w| w.results)
                .unwrap_or_default()
                .into_iter()
                .filter(|h| !h.url.is_empty())
                .map(|h| {
                    let mut r = SearchResult::new(h.url, h.title, h.description, "brave");
                    r.published = h.page_age;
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
