use super::{BackendError, BoxFut, SearchBackend};
use crate::model::SearchResult;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct NpmSearchResponse {
    #[serde(default)]
    objects: Vec<NpmObject>,
}
#[derive(Debug, Deserialize)]
struct NpmObject {
    #[serde(default)]
    package: NpmPackage,
}
#[derive(Debug, Default, Deserialize)]
struct NpmPackage {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    links: NpmLinks,
}
#[derive(Debug, Default, Deserialize)]
struct NpmLinks {
    #[serde(default)]
    npm: String,
}

/// npm registry search (official, unauthenticated; `size` max 250).
/// Used only for `packages` category deep searches.
pub struct NpmBackend {
    client: reqwest::Client,
}

impl NpmBackend {
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }
}

impl SearchBackend for NpmBackend {
    fn name(&self) -> &str {
        "npm-api"
    }
    fn search<'a>(
        &'a self,
        query: &'a str,
        count: usize,
        _lang: &'a str,
    ) -> BoxFut<'a, Result<Vec<SearchResult>, BackendError>> {
        Box::pin(async move {
            let size = count.clamp(1, 250).to_string();
            let resp = self
                .client
                .get("https://registry.npmjs.org/-/v1/search")
                .query(&[("text", query), ("size", &size)])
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
            let parsed: NpmSearchResponse = serde_json::from_slice(&bytes)
                .map_err(|e| BackendError::Parse(format!("npm json: {e}")))?;
            let mut out: Vec<SearchResult> = parsed
                .objects
                .into_iter()
                .map(|o| o.package)
                .filter(|p| !p.name.is_empty())
                .map(|p| {
                    let url = if p.links.npm.is_empty() {
                        format!("https://www.npmjs.com/package/{}", p.name)
                    } else {
                        p.links.npm.clone()
                    };
                    let snippet = match (&p.description, &p.version) {
                        (Some(d), Some(v)) if !v.is_empty() => format!("{d} (v{v})"),
                        (Some(d), _) => d.clone(),
                        (None, Some(v)) => format!("v{v}"),
                        (None, None) => String::new(),
                    };
                    SearchResult::new(url, p.name, snippet, "npm-api")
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
    fn parses_npm_shape() {
        let v: NpmSearchResponse = serde_json::from_str(
            r#"{"objects":[{"package":{"name":"tokio","description":"runtime","version":"1.0.0","links":{"npm":"https://www.npmjs.com/package/x"}}}]}"#,
        )
        .unwrap();
        assert_eq!(v.objects[0].package.name, "tokio");
    }
}
