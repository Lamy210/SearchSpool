use super::{BackendError, BoxFut, SearchBackend};
use crate::model::SearchResult;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct HexPackage {
    #[serde(default)]
    name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    meta: Option<HexMeta>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    latest_stable_version: Option<String>,
}
#[derive(Debug, Deserialize)]
struct HexMeta {
    #[serde(default)]
    description: Option<String>,
}

/// Hex.pm packages API (official, unauthenticated 100/min/IP; User-Agent
/// is REQUIRED by the API). Response is a top-level JSON array whose items
/// embed full release histories — we parse only name/url/description and
/// cap the body size.
pub struct HexBackend {
    client: reqwest::Client,
}

impl HexBackend {
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }
}

impl SearchBackend for HexBackend {
    fn name(&self) -> &str {
        "hex-api"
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
                .get("https://hex.pm/api/packages")
                .query(&[("search", query)])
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
            // Hex payloads embed full release histories: cap at 2 MiB.
            let bytes = super::read_capped(resp, 8_000_000).await?; // payloads embed full release histories
            let parsed: Vec<HexPackage> = serde_json::from_slice(&bytes)
                .map_err(|e| BackendError::Parse(format!("hex json: {e}")))?;
            let mut out: Vec<SearchResult> = parsed
                .into_iter()
                .filter(|p| !p.name.is_empty())
                .map(|p| {
                    let url = if p.html_url.is_empty() {
                        format!("https://hex.pm/packages/{}", p.name)
                    } else {
                        p.html_url.clone()
                    };
                    let desc = p
                        .meta
                        .as_ref()
                        .and_then(|m| m.description.clone())
                        .or(p.description.clone())
                        .unwrap_or_default();
                    let snippet = match &p.latest_stable_version {
                        Some(v) if !v.is_empty() => format!("{desc} (v{v})"),
                        _ => desc,
                    };
                    SearchResult::new(url, p.name, snippet, "hex-api")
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
    fn parses_hex_array_with_meta_description() {
        let v: Vec<HexPackage> = serde_json::from_str(
            r#"[{"name":"phoenix","html_url":"https://hex.pm/packages/phoenix","meta":{"description":"Web framework"},"latest_stable_version":"1.7.0","releases":[{"version":"1.7.0"}]}]"#,
        )
        .unwrap();
        assert_eq!(v[0].name, "phoenix");
        assert_eq!(
            v[0].meta.as_ref().unwrap().description.as_deref(),
            Some("Web framework")
        );
    }
}
