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

/// HTTP resource identity for FETCH caching: preserves path exactly
/// (trailing slash is significant), query exactly (order and every
/// parameter), only normalizing scheme/host case, default port and
/// fragment (never sent to a server). Deliberately separate from
/// `canonicalize` (ranking/dedup identity), which sorts query params,
/// strips tracking params and trailing slashes — conflating the two
/// can serve the wrong body/ETag for distinct HTTP resources.
pub fn fetch_key(raw: &str) -> String {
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
    fn fetch_key_distinguishes_resources_canonicalize_merges() {
        // Trailing slash is significant for HTTP identity...
        assert_ne!(
            fetch_key("https://e.example/docs"),
            fetch_key("https://e.example/docs/")
        );
        assert_eq!(
            canonicalize("https://e.example/docs"),
            canonicalize("https://e.example/docs/")
        );
        // ...query order and tracking-ish params are significant too.
        assert_ne!(
            fetch_key("https://e.example/a?a=1&b=2"),
            fetch_key("https://e.example/a?b=2&a=1")
        );
        assert_ne!(
            fetch_key("https://e.example/a?ref=v1"),
            fetch_key("https://e.example/a?ref=v2")
        );
        // Normalizations that ARE safe for HTTP identity:
        assert_eq!(
            fetch_key("HTTPS://E.example:443/a#frag"),
            fetch_key("https://e.example/a")
        );
    }

    #[test]
    fn canonical_keeps_root_slash() {
        assert_eq!(canonicalize("https://example.com/"), "https://example.com/");
    }
}
