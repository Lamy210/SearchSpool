use url::Url;

const TRACKING_KEYS: &[&str] = &[
    "fbclid", "gclid", "dclid", "msclkid", "ref", "ref_src", "mc_cid", "mc_eid", "igshid",
];

pub fn domain_of(raw: &str) -> String {
    match Url::parse(raw) {
        Ok(u) => u.host_str().unwrap_or("").to_ascii_lowercase(),
        Err(_) => String::new(),
    }
}

/// Canonical form for dedup/cache keys: lowercase scheme+host, default port
/// dropped, fragment dropped, tracking params dropped, query params sorted,
/// trailing slash stripped (except root).
pub fn canonicalize(raw: &str) -> String {
    let Ok(mut u) = Url::parse(raw) else {
        return raw.trim().to_string();
    };
    let _ = u.set_username("");
    let _ = u.set_password(None);
    u.set_fragment(None);
    if (u.scheme() == "http" && u.port() == Some(80))
        || (u.scheme() == "https" && u.port() == Some(443))
    {
        let _ = u.set_port(None);
    }
    let mut pairs: Vec<(String, String)> = u
        .query_pairs()
        .filter(|(k, _)| {
            let k = k.to_ascii_lowercase();
            !(k.starts_with("utm_") || TRACKING_KEYS.contains(&k.as_str()))
        })
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    pairs.sort();
    let mut qs = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in &pairs {
        qs.append_pair(k, v);
    }
    let q = qs.finish();
    u.set_query(if q.is_empty() { None } else { Some(&q) });
    if u.path().len() > 1 && u.path().ends_with('/') {
        let trimmed = u.path().trim_end_matches('/').to_string();
        u.set_path(&trimmed);
    }
    u.to_string()
}

pub fn normalize_query(q: &str) -> String {
    q.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn canonical_strips_tracking_fragment_and_default_port() {
        assert_eq!(
            canonicalize("HTTPS://Example.COM:443/a/?utm_source=x&b=1&a=2#frag"),
            "https://example.com/a?a=2&b=1"
        );
    }
    #[test]
    fn canonical_keeps_root_slash() {
        assert_eq!(canonicalize("https://example.com/"), "https://example.com/");
    }
}
