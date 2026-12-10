use scraper::{Html, Node};
type Ref<'a> = ego_tree::NodeRef<'a, Node>;

#[derive(Debug, Clone)]
pub struct ExtractedPage {
    pub title: String,
    pub text: String,
    pub published: Option<String>,
}

/// Extract text from a PDF's content streams (change 015): scans for
/// stream...endstream blocks, reads each stream's dictionary /Filter
/// (no filter => raw content; sole FlateDecode => inflate; anything
/// else => stream skipped), and collects Tj / TJ / ' / " strings.
/// Global extracted-text cap bounds total work regardless of stream
/// count. No OCR — image-only/encrypted PDFs yield "".
pub fn extract_pdf_text(bytes: &[u8]) -> String {
    // Encrypted documents cannot be parsed without the password;
    // refuse up front rather than emitting garbage (review M1).
    if find_subslice(bytes, b"/Encrypt").is_some() {
        return String::new();
    }
    // Byte-length cap (O(1) check per stream boundary; counting chars
    // per iteration was quadratic — review HIGH-1).
    const MAX_OUT_BYTES: usize = 2_000_000;
    let mut out = String::new();
    let mut i = 0usize;
    while i + 6 <= bytes.len() && out.len() < MAX_OUT_BYTES {
        if &bytes[i..i + 6] == b"stream" && !bytes[..i].ends_with(b"end") {
            let mut start = i + 6;
            if bytes.get(start) == Some(&b'\r') {
                start += 1;
            }
            if bytes.get(start) == Some(&b'\n') {
                start += 1;
            }
            let end = find_subslice(&bytes[start..], b"endstream")
                .map(|e| start + e)
                .unwrap_or(bytes.len());
            let raw = trim_one_eol(&bytes[start..end]);
            let filters = stream_filters(&bytes[..start]);
            let content: Option<Vec<u8>> = if filters.is_empty() {
                // No /Filter: genuinely uncompressed only.
                Some(raw.to_vec())
            } else if filters.len() == 1 && filters[0] == "FlateDecode" {
                inflate_flate(raw)
            } else {
                None // DCTDecode/JBIG2/ASCII85/...: not text content we parse
            };
            if let Some(content) = content {
                parse_pdf_content(&content, &mut out);
            }
            i = end + 9;
        } else {
            i += 1;
        }
    }
    // CID-font garbage guard (review M1): mostly-replacement-char output
    // is worse than the clear empty-PDF error downstream.
    let total = out.chars().count();
    if total > 0 {
        let bad = out.chars().filter(|c| *c == '\u{FFFD}').count();
        if bad * 5 > total {
            return String::new();
        }
    }
    out
}

/// /Filter names from the dictionary preceding a stream keyword.
fn stream_filters(before: &[u8]) -> Vec<String> {
    // Anchor to the region after the previous `endstream` so a prior
    // stream's /Filter within the window cannot win (review HIGH-2).
    let region_start = rfind_subslice(before, b"endstream")
        .map(|e| e + 9)
        .unwrap_or(0);
    let lo = region_start.max(before.len().saturating_sub(4096));
    let window = &before[lo..];
    let Some(fpos) = rfind_subslice(window, b"/Filter") else {
        return Vec::new();
    };
    // Parse only the /Filter VALUE: a single /Name, or [/Name ...].
    let mut i = fpos + 7;
    let skip_ws = |i: &mut usize| {
        while *i < window.len() && matches!(window[*i], b' ' | b'\t' | b'\n' | b'\r' | 0x0C | 0) {
            *i += 1;
        }
    };
    skip_ws(&mut i);
    // Indirect reference (/Filter 5 0 R): fail-closed skip sentinel —
    // never conflated with "no filter" (raw parse).
    if window.get(i).map(|b| b.is_ascii_digit()).unwrap_or(false) {
        return vec!["__indirect__".to_string()];
    }
    let in_array = window.get(i) == Some(&b'[');
    if in_array {
        i += 1;
    }
    let mut out = Vec::new();
    loop {
        skip_ws(&mut i);
        if window.get(i) != Some(&b'/') {
            break;
        }
        let start = i + 1;
        let mut j = start;
        while j < window.len() && window[j].is_ascii_alphanumeric() {
            j += 1;
        }
        if j == start {
            break;
        }
        out.push(String::from_utf8_lossy(&window[start..j]).into_owned());
        i = j;
        if !in_array {
            break;
        }
        if out.len() >= 4 {
            break;
        }
    }
    out
}

fn find_subslice(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn rfind_subslice(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).rposition(|w| w == needle)
}

/// Trim exactly one trailing EOL sequence (the separator before
/// `endstream`), never payload bytes (review LOW).
fn trim_one_eol(b: &[u8]) -> &[u8] {
    if b.ends_with(b"\r\n") {
        &b[..b.len() - 2]
    } else if b.ends_with(b"\n") || b.ends_with(b"\r") {
        &b[..b.len() - 1]
    } else {
        b
    }
}

fn inflate_flate(raw: &[u8]) -> Option<Vec<u8>> {
    use std::io::Read;
    const CAP: u64 = 8 * 1024 * 1024;
    let mut v = Vec::new();
    if flate2::read::ZlibDecoder::new(raw)
        .take(CAP + 1)
        .read_to_end(&mut v)
        .is_ok()
        && !v.is_empty()
    {
        return Some(v);
    }
    let mut v2 = Vec::new();
    if flate2::read::DeflateDecoder::new(raw)
        .take(CAP + 1)
        .read_to_end(&mut v2)
        .is_ok()
        && !v2.is_empty()
    {
        return Some(v2);
    }
    None
}

fn pdf_string_bytes(raw: &[u8]) -> String {
    // UTF-16BE with BOM (common in PDF metadata/hex strings).
    if raw.len() >= 2 && raw[0] == 0xFE && raw[1] == 0xFF {
        let mut units = Vec::with_capacity(raw.len() / 2);
        let mut k = 2usize;
        while k + 1 < raw.len() {
            units.push(u16::from_be_bytes([raw[k], raw[k + 1]]));
            k += 2;
        }
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(raw).into_owned()
}

/// Parse one content stream: collect literal/hex strings shown via
/// Tj/TJ/'/" operators, newlines on T*/Td/TD. Best-effort by design.
fn parse_pdf_content(content: &[u8], out: &mut String) {
    let is_ws = |b: u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0C | 0);
    let mut i = 0usize;
    let mut pending: Vec<String> = Vec::new();
    let mut in_array = false;
    while i < content.len() {
        let b = content[i];
        if b == b'%' {
            while i < content.len() && content[i] != b'\n' && content[i] != b'\r' {
                i += 1;
            }
            continue;
        }
        if b == b'(' {
            let (s, next) = parse_literal_string(content, i);
            if in_array {
                pending.push(s);
            } else {
                pending = vec![s];
            }
            i = next;
            continue;
        }
        if b == b'<' && content.get(i + 1) == Some(&b'<') {
            // Dictionary (e.g. marked-content properties): skip to '>>'.
            match find_subslice(&content[i + 2..], b">>") {
                Some(rel) => {
                    i = i + 2 + rel + 2;
                    continue;
                }
                None => break,
            }
        }
        if b == b'>' {
            i += 1;
            continue;
        }
        if b == b'<' && content.get(i + 1) != Some(&b'<') {
            match content[i + 1..].iter().position(|&c| c == b'>') {
                Some(rel) => {
                    let hex: Vec<u8> = content[i + 1..i + 1 + rel]
                        .iter()
                        .filter(|c| c.is_ascii_hexdigit())
                        .cloned()
                        .collect();
                    let mut bytes = Vec::new();
                    let mut hex = hex;
                    if hex.len() % 2 == 1 {
                        hex.push(b'0');
                    }
                    let mut j = 0;
                    while j + 1 < hex.len() {
                        let hi = (hex[j] as char).to_digit(16).unwrap_or(0) as u8;
                        let lo = (hex[j + 1] as char).to_digit(16).unwrap_or(0) as u8;
                        bytes.push((hi << 4) | lo);
                        j += 2;
                    }
                    let s = pdf_string_bytes(&bytes);
                    if in_array {
                        pending.push(s);
                    } else {
                        pending = vec![s];
                    }
                    i = i + 1 + rel + 1;
                    continue;
                }
                None => break,
            }
        }
        if b == b'[' {
            in_array = true;
            pending.clear();
            i += 1;
            continue;
        }
        if b == b']' {
            in_array = false;
            i += 1;
            continue;
        }
        if is_ws(b) {
            i += 1;
            continue;
        }
        // Operator token (letters, *, ', ").
        let start = i;
        while i < content.len()
            && !is_ws(content[i])
            && !matches!(content[i], b'(' | b'<' | b'[' | b']' | b'>' | b'%')
        {
            i += 1;
        }
        if i == start {
            // Delimiter not handled above: guarantee progress.
            i += 1;
            continue;
        }
        let op = &content[start..i];
        match op {
            b"Tj" | b"'" | b"\"" => {
                if !pending.is_empty() {
                    out.push_str(&pending.join(" "));
                    out.push('\n');
                    pending.clear();
                }
            }
            b"TJ" => {
                if !pending.is_empty() {
                    out.push_str(&pending.join(""));
                    out.push('\n');
                    pending.clear();
                }
            }
            b"T*" | b"Td" | b"TD" => {
                out.push('\n');
                pending.clear();
            }
            _ => {}
        }
    }
}

/// Parse a PDF literal string starting at `(`; returns (text, next index).
fn parse_literal_string(b: &[u8], mut i: usize) -> (String, usize) {
    i += 1; // consume (
    let mut depth = 1usize;
    let mut out: Vec<u8> = Vec::new();
    while i < b.len() {
        match b[i] {
            b'\\' => {
                i += 1;
                match b.get(i) {
                    Some(b'n') => out.push(b'\n'),
                    Some(b'r') => out.push(b'\r'),
                    Some(b't') => out.push(b'\t'),
                    Some(b'b') => out.push(0x08),
                    Some(b'f') => out.push(0x0C),
                    Some(c @ (b'(' | b')' | b'\\')) => out.push(*c),
                    Some(c) => {
                        if c.is_ascii_digit() {
                            let mut val: u32 = (*c - b'0') as u32;
                            for _ in 0..2 {
                                match b.get(i + 1) {
                                    Some(d) if d.is_ascii_digit() => {
                                        val = val * 8 + (*d - b'0') as u32;
                                        i += 1;
                                    }
                                    _ => break,
                                }
                            }
                            out.push(val as u8);
                        } else if *c == b'\r' {
                            // Line continuation "\<CRLF>": emit nothing,
                            // consume the LF of the pair too.
                            if b.get(i + 1) == Some(&b'\n') {
                                i += 1;
                            }
                        } else if *c == b'\n' {
                            // Line continuation "\<LF>": emit nothing.
                        } else {
                            out.push(*c);
                        }
                    }
                    None => {}
                }
                i += 1;
            }
            b'(' => {
                depth += 1;
                out.push(b'(');
                i += 1;
            }
            b')' => {
                depth -= 1;
                i += 1;
                if depth == 0 {
                    break;
                }
                out.push(b')');
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    (pdf_string_bytes(&out), i)
}

/// Extract main content as markdown-ish plain text.
/// Primary: dom_smoothie (Readability port). Fallback: strip boilerplate
/// tags and take <main>/<article>/body. Code blocks, tables and headings
/// are preserved in a token-cheap text form.
/// JSON-LD `articleBody` rescue (SPA/product pages where DOM extraction
/// yields only boilerplate): returns the longest articleBody string found.
fn json_ld_rescue(html: &str) -> Option<String> {
    fn find_article_body(v: &serde_json::Value, best: &mut Option<String>) {
        match v {
            serde_json::Value::Object(m) => {
                if let Some(serde_json::Value::String(s)) = m.get("articleBody") {
                    if best.as_ref().map(|b| s.len() > b.len()).unwrap_or(true) && s.len() >= 80 {
                        *best = Some(s.clone());
                    }
                }
                for (_, val) in m {
                    find_article_body(val, best);
                }
            }
            serde_json::Value::Array(a) => {
                for val in a {
                    find_article_body(val, best);
                }
            }
            _ => {}
        }
    }
    let doc = Html::parse_document(html);
    let Ok(sel) = scraper::Selector::parse("script[type=\"application/ld+json\"]") else {
        return None;
    };
    let mut best: Option<String> = None;
    for n in doc.select(&sel) {
        let raw: String = n.text().collect();
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
            find_article_body(&v, &mut best);
        }
    }
    best
}

/// Iterative DOM depth measure (no recursion). Pages deeper than the
/// cap skip the Readability candidate entirely (its internal scoring
/// walks are not depth-bounded by us) and use the guarded heuristic path.
fn max_dom_depth(html: &str) -> usize {
    let doc = Html::parse_document(html);
    let mut max = 0usize;
    let mut stack: Vec<(Ref, usize)> = doc.tree.root().children().map(|c| (c, 1)).collect();
    while let Some((node, depth)) = stack.pop() {
        if matches!(node.value(), Node::Element(_)) {
            max = max.max(depth);
            if max > 100 {
                return max;
            }
        }
        for c in node.children() {
            stack.push((c, depth + 1));
        }
    }
    max
}

fn heuristic_text(html: &str, url: &str) -> String {
    let doc = Html::parse_document(html);
    let body_html = {
        let sel_main = scraper::Selector::parse("article, main").unwrap();
        if let Some(n) = doc.select(&sel_main).next() {
            n.html()
        } else {
            let sel_body = scraper::Selector::parse("body").unwrap();
            doc.select(&sel_body)
                .next()
                .map(|n| n.html())
                .unwrap_or_else(|| html.to_string())
        }
    };
    html_fragment_to_text(&body_html, url)
}

/// Candidate scoring for the extraction cascade (Trafilatura-style):
/// structural richness (headings/code) is a strong signal that a candidate
/// is the real article rather than a boilerplate-heavy subtree.
fn candidate_score(text: &str) -> f64 {
    let mut s = text.chars().count() as f64;
    if text.contains("```") {
        s += 800.0;
    }
    s += text
        .lines()
        .filter(|l| l.trim_start().starts_with('#'))
        .count() as f64
        * 200.0;
    s += text.matches(" | ").count() as f64 * 50.0;
    s
}

pub fn extract_html(html: &str, url: &str) -> ExtractedPage {
    let heuristic = heuristic_text(html, url);
    let too_deep = max_dom_depth(html) > 100;
    if !too_deep {
        if let Ok(mut r) = dom_smoothie::Readability::new(html.to_string(), Some(url), None) {
            if let Ok(article) = r.parse() {
                let text = html_fragment_to_text(&article.content, url);
                if text.trim().chars().count() >= 80 {
                    // Cascade: if the semantic <article>/<main> candidate is
                    // structurally richer (code/headings) and not tiny compared
                    // to the Readability pick, prefer it — Readability can pick
                    // a long sidebar subtree on boilerplate-heavy pages.
                    // JSON-LD rescue must be reachable even when Readability
                    // returned >=80 chars of boilerplate (review M11).
                    let lacks_structure = !text.contains("```")
                        && !text.lines().any(|l| l.trim_start().starts_with('#'));
                    if lacks_structure {
                        if let Some(body) = json_ld_rescue(html) {
                            if body.chars().count() > text.chars().count() * 2 {
                                return ExtractedPage {
                                    title: non_empty(article.title.to_string())
                                        .unwrap_or_else(|| title_fallback(html, url)),
                                    text: body,
                                    published: article
                                        .published_time
                                        .as_ref()
                                        .map(|s| s.to_string()),
                                };
                            }
                        }
                    }
                    let h_len = heuristic.chars().count();
                    let t_len = text.chars().count();
                    let code_only_in_heuristic = heuristic.contains("```") && !text.contains("```");
                    let headings_only_in_heuristic =
                        heuristic.lines().any(|l| l.trim_start().starts_with('#'))
                            && !text.lines().any(|l| l.trim_start().starts_with('#'))
                            && h_len * 2 >= t_len;
                    let prefer_heuristic = h_len >= 80
                        && (code_only_in_heuristic
                            || headings_only_in_heuristic
                            || (candidate_score(&heuristic) > candidate_score(&text)
                                && h_len * 5 >= t_len * 2));
                    if prefer_heuristic {
                        return ExtractedPage {
                            title: non_empty(article.title.to_string())
                                .unwrap_or_else(|| title_fallback(html, url)),
                            text: heuristic,
                            published: article.published_time.as_ref().map(|s| s.to_string()),
                        };
                    }
                    return ExtractedPage {
                        title: non_empty(article.title.to_string())
                            .unwrap_or_else(|| title_fallback(html, url)),
                        text,
                        published: article.published_time.as_ref().map(|s| s.to_string()),
                    };
                }
            }
        }
    }
    if let Some(body) = json_ld_rescue(html) {
        if body.chars().count() > heuristic.chars().count() {
            return ExtractedPage {
                title: title_fallback(html, url),
                text: body,
                published: None,
            };
        }
    }
    ExtractedPage {
        title: title_fallback(html, url),
        text: heuristic,
        published: None,
    }
}

fn non_empty(s: String) -> Option<String> {
    let t = s.trim().to_string();
    if t.is_empty() {
        None
    } else {
        Some(t)
    }
}

fn title_fallback(html: &str, url: &str) -> String {
    let doc = Html::parse_document(html);
    if let Ok(sel) = scraper::Selector::parse("title") {
        if let Some(n) = doc.select(&sel).next() {
            if let Some(t) = non_empty(n.text().collect::<String>()) {
                return t;
            }
        }
    }
    url.to_string()
}

const SKIP_TAGS: &[&str] = &[
    "script", "style", "noscript", "svg", "button", "form", "nav", "aside", "footer", "header",
    "select", "textarea", "input", "iframe", "video", "audio",
];

pub fn html_fragment_to_text(fragment: &str, base_url: &str) -> String {
    let doc = Html::parse_fragment(fragment);
    let mut out = String::new();
    for node in doc.tree.root().children() {
        walk(node, base_url, &mut out, 0);
    }
    normalize_ws(&out)
}

fn elem_name(node: &scraper::node::Node) -> Option<String> {
    match node {
        Node::Element(e) => Some(e.name.local.to_string().to_ascii_lowercase()),
        _ => None,
    }
}

const MAX_WALK_DEPTH: usize = 64;

fn walk(node: Ref, base: &str, out: &mut String, depth: usize) {
    if depth > MAX_WALK_DEPTH {
        collect_text_iterative(node, out);
        return;
    }
    match node.value() {
        Node::Text(t) => {
            let s = t.text.trim();
            if !s.is_empty() {
                let need_space = !out.is_empty() && !out.ends_with(['\n', ' ', '>', '-']);
                if need_space {
                    out.push(' ');
                }
                out.push_str(s);
            }
        }
        Node::Element(el) => {
            let name = el.name.local.to_string().to_ascii_lowercase();
            if SKIP_TAGS.contains(&name.as_str()) {
                return;
            }
            match name.as_str() {
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    push_blank(out);
                    out.push_str(&"#".repeat(name[1..].parse::<usize>().unwrap_or(2)));
                    out.push(' ');
                    for c in node.children() {
                        walk_inline(c, base, out, depth + 1);
                    }
                    out.push_str("\n\n");
                }
                "pre" => {
                    push_blank(out);
                    out.push_str("```\n");
                    collect_text(node, out, depth + 1);
                    out.push_str("\n```\n\n");
                }
                "code" => {
                    out.push('`');
                    collect_text(node, out, depth + 1);
                    out.push('`');
                }
                "table" => {
                    push_blank(out);
                    walk_table(node, base, out, depth + 1);
                    out.push_str("\n\n");
                }
                "tr" => {
                    let mut cells = Vec::new();
                    for c in node.children() {
                        if let Some(n) = elem_name(c.value()) {
                            if n == "td" || n == "th" {
                                let mut s = String::new();
                                for cc in c.children() {
                                    walk_inline(cc, base, &mut s, depth + 1);
                                }
                                cells.push(s.trim().to_string());
                            }
                        }
                    }
                    if !cells.is_empty() {
                        out.push_str(&cells.join(" | "));
                        out.push('\n');
                    }
                }
                "li" => {
                    if !out.ends_with('\n') && !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str("- ");
                    for c in node.children() {
                        walk(c, base, out, depth + 1);
                    }
                    out.push('\n');
                }
                "blockquote" => {
                    push_blank(out);
                    out.push_str("> ");
                    for c in node.children() {
                        walk_inline(c, base, out, depth + 1);
                    }
                    out.push_str("\n\n");
                }
                "p" | "div" | "section" | "article" | "main" | "ul" | "ol" | "figure"
                | "figcaption" => {
                    let before_len = out.len();
                    for c in node.children() {
                        walk(c, base, out, depth + 1);
                    }
                    if name == "p" && out.len() > before_len {
                        out.push_str("\n\n");
                    } else if (name == "ul" || name == "ol") && out.len() > before_len {
                        out.push('\n');
                    }
                }
                "br" => out.push(' '),
                "a" => {
                    // Link text only: URLs are already known to the caller and
                    // inline URLs are a major token sink.
                    for c in node.children() {
                        walk_inline(c, base, out, depth + 1);
                    }
                    let _ = base;
                }
                "strong" | "b" | "em" | "i" | "span" | "small" => {
                    for c in node.children() {
                        walk_inline(c, base, out, depth + 1);
                    }
                }
                _ => {
                    for c in node.children() {
                        walk(c, base, out, depth + 1);
                    }
                }
            }
        }
        _ => {}
    }
}

fn walk_inline(node: Ref, _base: &str, out: &mut String, depth: usize) {
    if depth > MAX_WALK_DEPTH {
        collect_text_iterative(node, out);
        return;
    }
    // Inline rendering inside headings/links: text + code markers only.
    match node.value() {
        Node::Text(t) => {
            let s = t.text.trim();
            if !s.is_empty() {
                if !out.is_empty() && !out.ends_with([' ', '\n', '>']) {
                    out.push(' ');
                }
                out.push_str(s);
            }
        }
        Node::Element(el) => {
            let name = el.name.local.to_string().to_ascii_lowercase();
            if SKIP_TAGS.contains(&name.as_str()) {
                return;
            }
            if name == "code" {
                out.push('`');
                collect_text(node, out, depth + 1);
                out.push('`');
                return;
            }
            if name == "br" {
                out.push(' ');
                return;
            }
            for c in node.children() {
                walk_inline(c, _base, out, depth + 1);
            }
        }
        _ => {}
    }
}

/// Iterative (explicit-stack) text collection for over-deep subtrees:
/// preserves all descendant text without recursive stack growth.
/// Node budget bounds work on pathological pages.
fn collect_text_iterative(node: Ref, out: &mut String) {
    let mut stack: Vec<Ref> = vec![node];
    let mut visited = 0usize;
    while let Some(n) = stack.pop() {
        visited += 1;
        if visited > 100_000 {
            break;
        }
        match n.value() {
            Node::Text(t) => {
                out.push_str(&t.text);
                out.push(' ');
            }
            Node::Element(el) => {
                let nm = el.name.local.to_string().to_ascii_lowercase();
                if nm == "br" {
                    out.push('\n');
                    continue;
                }
                if SKIP_TAGS.contains(&nm.as_str()) {
                    continue;
                }
                let mut kids: Vec<Ref> = n.children().collect();
                kids.reverse();
                stack.extend(kids);
            }
            _ => {}
        }
    }
}

fn collect_text(node: Ref, out: &mut String, depth: usize) {
    match node.value() {
        Node::Text(t) => out.push_str(&t.text),
        Node::Element(n) if n.name.local.to_string().eq_ignore_ascii_case("br") => out.push('\n'),
        Node::Element(_) if depth > MAX_WALK_DEPTH => {
            collect_text_iterative(node, out);
        }
        _ => {
            for c in node.children() {
                collect_text(c, out, depth + 1);
            }
        }
    }
}

fn walk_table(node: Ref, base: &str, out: &mut String, depth: usize) {
    if depth > MAX_WALK_DEPTH {
        collect_text_iterative(node, out);
        return;
    }
    for c in node.children() {
        match c.value() {
            Node::Element(e) if e.name.local.to_string().eq_ignore_ascii_case("tr") => {
                // reuse tr handling via walk on a temp buffer segment
                walk(c, base, out, depth + 1);
            }
            Node::Element(_) => walk_table(c, base, out, depth + 1),
            _ => {}
        }
    }
}

fn push_blank(out: &mut String) {
    if !out.is_empty() && !out.ends_with("\n\n") {
        if out.ends_with('\n') {
            out.push('\n');
        } else {
            out.push_str("\n\n");
        }
    }
}

fn normalize_ws(s: &str) -> String {
    // Fence-aware: lines inside ``` blocks keep indentation verbatim
    // (code structure is information), prose lines are trimmed/collapsed.
    // Any fence line toggles in/out of a code block (content lines that
    // look like fences are vanishingly rare in extracted article code).
    let mut out = String::with_capacity(s.len());
    let mut nl = 0usize;
    let mut in_fence = false;
    for line in s.lines() {
        let trimmed = line.trim();
        let is_fence = trimmed.starts_with("```");
        if in_fence || is_fence {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(line.trim_end());
            out.push('\n');
            if is_fence {
                in_fence = !in_fence;
            }
            nl = 0;
            continue;
        }
        if trimmed.is_empty() {
            nl += 1;
            if nl <= 2 && !out.is_empty() {
                out.push('\n');
            }
            continue;
        }
        nl = 0;
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(trimmed);
        out.push('\n');
    }
    out.trim().to_string()
}

/// Rough token estimate for budgeting. NOT a claim of true tokenizer
/// counts: CJK ≈1 tok/char; ASCII non-whitespace ≈1 tok per 3 chars
/// (prose averages ~4 chars/token, but code/identifiers/URLs are denser —
/// 3 is the conservative budgeting choice); ASCII whitespace ≈1 per 8.
/// Callers must still hard-cap characters where exactness matters.
pub fn estimate_tokens(text: &str) -> usize {
    let mut cjk = 0usize;
    let mut ascii_nonws = 0usize;
    let mut ascii_ws = 0usize;
    for c in text.chars() {
        if ('\u{4e00}'..='\u{9fff}').contains(&c)
            || ('\u{3040}'..='\u{30ff}').contains(&c)
            || ('\u{ac00}'..='\u{d7af}').contains(&c)
        {
            cjk += 1;
        } else if c.is_ascii() {
            if c.is_whitespace() {
                ascii_ws += 1;
            } else {
                ascii_nonws += 1;
            }
        } else {
            cjk += 1;
        }
    }
    cjk + ascii_nonws.div_ceil(3) + ascii_ws.div_ceil(8)
}

/// Truncate a single oversize block to a token budget (proportionally by
/// characters, then trimmed until the estimate fits). Fenced code keeps a
/// closing fence. Used so one giant <pre>/table/prose block cannot blow
/// the budget whole (review M2).
pub fn truncate_to_tokens(block: &str, budget: usize) -> String {
    if estimate_tokens(block) <= budget {
        return block.to_string();
    }
    let total_est = estimate_tokens(block).max(1);
    let keep_chars = (block.chars().count() * budget / total_est).max(1);
    let mut out: String = block.chars().take(keep_chars).collect();
    while estimate_tokens(&out) > budget && out.chars().count() > 1 {
        out.pop();
    }
    if block.trim_start().starts_with("```") && !out.trim_end().ends_with("```") {
        out.push_str("\n```");
    }
    out
}

pub fn tokenize_query(q: &str) -> Vec<String> {
    let is_cjk = |c: char| {
        ('\u{4e00}'..='\u{9fff}').contains(&c)
            || ('\u{3040}'..='\u{30ff}').contains(&c)
            || ('\u{ac00}'..='\u{d7af}').contains(&c)
    };
    let lower = q.to_lowercase();
    let mut terms: Vec<String> = Vec::new();
    let mut cur = String::new();
    let flush = |cur: &mut String, terms: &mut Vec<String>| {
        if cur.chars().count() >= 2 {
            // CJK runs: emit bigrams + whole run
            let chars: Vec<char> = cur.chars().collect();
            if chars.iter().any(|c| is_cjk(*c)) {
                if chars.len() >= 2 {
                    for w in chars.windows(2) {
                        terms.push(w.iter().collect());
                    }
                }
            } else {
                terms.push(cur.clone());
            }
        }
        cur.clear();
    };
    for c in lower.chars() {
        if c.is_alphanumeric() {
            cur.push(c);
        } else {
            flush(&mut cur, &mut terms);
        }
    }
    flush(&mut cur, &mut terms);
    terms.sort();
    terms.dedup();
    terms
}

fn block_score(block: &str, terms: &[String]) -> f64 {
    if terms.is_empty() {
        return 0.0;
    }
    let lower = block.to_lowercase();
    let mut score = 0.0;
    for t in terms {
        let n = lower.matches(t).count() as f64;
        score += n;
    }
    if block.trim_start().starts_with('#') {
        score *= 1.5;
    }
    if block.contains("```") {
        score *= 1.5; // code blocks with any term match are valuable
    }
    score
}

/// Split over-long prose blocks at sentence boundaries (never code fences
/// or tables) into <=~300-token pieces so selection granularity is fine.
fn split_long_blocks(blocks: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for b in blocks {
        if b.starts_with("```") || b.contains(" | ") || estimate_tokens(b) <= 300 {
            out.push(b.to_string());
            continue;
        }
        let mut cur = String::new();
        for sent in b.split_inclusive(['。', '！', '？', '\n']) {
            if estimate_tokens(&cur) + estimate_tokens(sent) > 300 && !cur.is_empty() {
                out.push(cur.trim().to_string());
                cur = String::new();
            }
            cur.push_str(sent);
        }
        // Also split remaining long run on ". " boundaries roughly
        if estimate_tokens(&cur) > 300 {
            let mut piece = String::new();
            for part in cur.split_inclusive(". ") {
                if estimate_tokens(&piece) + estimate_tokens(part) > 300 && !piece.is_empty() {
                    out.push(piece.trim().to_string());
                    piece = String::new();
                }
                piece.push_str(part);
            }
            cur = piece;
        }
        if !cur.trim().is_empty() {
            out.push(cur.trim().to_string());
        }
    }
    out
}

/// Select the most query-relevant blocks within a token budget, preserving
/// document order and always keeping the opening block when it fits.
/// With an empty query this is plain head-truncation at block boundaries.
/// Non-adjacent selections are joined with " [...] ".
pub fn relevance_extract(text: &str, query: &str, budget_tokens: usize) -> String {
    relevance_extract_offset(text, query, budget_tokens, 0)
}

pub fn relevance_extract_offset(
    text: &str,
    query: &str,
    budget_tokens: usize,
    offset_tokens: usize,
) -> String {
    if budget_tokens == 0 {
        return String::new();
    }
    let raw_blocks: Vec<&str> = text
        .split("\n\n")
        .map(|b| b.trim())
        .filter(|b| !b.is_empty())
        .collect();
    let owned = split_long_blocks(&raw_blocks);
    let blocks: Vec<&str> = owned.iter().map(|s| s.as_str()).collect();
    if blocks.is_empty() {
        return String::new();
    }
    let terms = tokenize_query(query);
    let total = estimate_tokens(text);
    if total <= budget_tokens && offset_tokens == 0 {
        return text.to_string();
    }
    if terms.is_empty() {
        // Head slice starting at offset_tokens (Context7-style paging).
        let mut out = String::new();
        let mut seen = 0usize;
        let mut used = 0usize;
        for b in &blocks {
            let t = estimate_tokens(b);
            if seen + t <= offset_tokens {
                seen += t;
                continue;
            }
            if used + t > budget_tokens {
                if out.is_empty() {
                    out.push_str(&truncate_to_tokens(b, budget_tokens));
                }
                break;
            }
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str(b);
            used += t;
            seen += t;
        }
        return out;
    }
    let mut scored: Vec<(usize, f64)> = blocks
        .iter()
        .enumerate()
        .map(|(i, b)| (i, block_score(b, &terms)))
        .collect();
    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut chosen: Vec<usize> = Vec::new();
    let mut used = 0usize;
    // Always try to keep the opening block (title/intro) if it fits.
    let first_tokens = estimate_tokens(blocks[0]);
    if first_tokens <= budget_tokens {
        chosen.push(0);
        used += first_tokens;
    }
    for (i, s) in &scored {
        if *s <= 0.0 {
            break;
        }
        if chosen.contains(i) {
            continue;
        }
        let t = estimate_tokens(blocks[*i]);
        if used + t <= budget_tokens {
            chosen.push(*i);
            used += t;
        }
    }
    if chosen.is_empty() {
        // Nothing scored (no term matches): fall back to head truncation.
        return relevance_extract_offset(text, "", budget_tokens, offset_tokens);
    }
    chosen.sort_unstable();
    let mut out = String::new();
    let _ = &out;
    let mut prev: Option<usize> = None;
    for &i in &chosen {
        if let Some(p) = prev {
            out.push_str(if i > p + 1 { "\n\n[...]\n\n" } else { "\n\n" });
        }
        prev = Some(i);
        out.push_str(blocks[i]);
    }
    truncate_to_tokens(&out, budget_tokens)
}

#[cfg(test)]
mod tests {
    use super::*;
    const PAGE: &str = "<html><head><title>Rust Async</title></head><body><nav>menu junk</nav><article><h1>Rust async networking</h1><p>Tokio provides an asynchronous runtime for networking services with low overhead.</p><p>Cooking pasta needs boiling salted water and fresh tomatoes for dinner tonight.</p><pre>tokio::main\nasync fn main() { server().await }</pre><p>Version 1.75 improved the async runtime scheduler fairness.</p></article></body></html>";

    #[test]
    fn extracts_main_and_code() {
        let ex = extract_html(PAGE, "https://example.com/rust");
        assert!(ex.text.contains("Tokio"), "text: {}", ex.text);
        assert!(
            ex.text.contains("async fn main"),
            "code preserved: {}",
            ex.text
        );
        assert!(!ex.text.contains("menu junk"), "nav stripped: {}", ex.text);
    }
    #[test]
    fn relevance_picks_matching_blocks() {
        let ex = extract_html(PAGE, "https://example.com/rust");
        let out = relevance_extract(&ex.text, "tokio async runtime", 60);
        assert!(out.to_lowercase().contains("tokio"), "out: {out}");
        assert!(
            estimate_tokens(&out) <= 90,
            "budget overshoot: {} tok",
            estimate_tokens(&out)
        );
    }
    #[test]
    fn token_estimate_sanity() {
        assert!(
            estimate_tokens("hello world this is english text") <= 12,
            "got {}",
            estimate_tokens("hello world this is english text")
        );
        assert!(estimate_tokens("これは日本語のテキストです") >= 8);
    }
    #[test]
    fn cjk_query_bigrams() {
        let terms = tokenize_query("Rustの非同期処理");
        assert!(
            terms.iter().any(|t| t == "非同") || terms.len() >= 2,
            "{terms:?}"
        );
    }
    #[test]
    fn deeply_nested_page_does_not_overflow() {
        let depth = 300;
        let open: String = "<div>".repeat(depth);
        let close: String = "</div>".repeat(depth);
        let html = format!("<html><head><title>Deep</title></head><body>{open}<p>deep needle text here for testing purposes today</p>{close}</body></html>");
        let ex = extract_html(&html, "https://example.com/deep");
        assert!(
            ex.text.contains("deep needle"),
            "text tail: {}",
            &ex.text[ex.text.len().saturating_sub(120)..]
        );
    }

    #[test]
    fn table_rows_preserved() {
        let html = "<html><body><article><table><tr><td>a</td><td>1</td></tr><tr><td>b</td><td>2</td></tr></table><p>Some explanatory paragraph about the table contents here.</p></article></body></html>";
        let ex = extract_html(html, "https://example.com/t");
        assert!(ex.text.contains("a | 1"), "text: {}", ex.text);
    }
}

#[cfg(test)]
mod pdf_tests {
    use super::*;
    fn pdf_with_stream(stream: &[u8]) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(b"%PDF-1.4\n1 0 obj\n<< /Length ");
        v.extend_from_slice(stream.len().to_string().as_bytes());
        v.extend_from_slice(b" >>\nstream\n");
        v.extend_from_slice(stream);
        v.extend_from_slice(b"\nendstream\nendobj\n%%EOF");
        v
    }
    #[test]
    fn extracts_tj_and_tj_array_uncompressed() {
        let content = b"BT (Hello) Tj [(Wor) 10 (ld)] TJ (again) ' ET";
        let pdf = pdf_with_stream(content);
        let text = extract_pdf_text(&pdf);
        assert!(text.contains("Hello"), "{text}");
        assert!(text.contains("World"), "{text}");
        assert!(text.contains("again"), "{text}");
    }
    #[test]
    fn extracts_flate_stream_and_hex() {
        use std::io::Write;
        let content = b"BT <48656C6C6F> Tj (flate) Tj ET";
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(content).unwrap();
        let comp = enc.finish().unwrap();
        // Real FlateDecode streams declare /Filter in the dict.
        let mut pdf = Vec::new();
        pdf.extend_from_slice(b"%PDF-1.4\n1 0 obj\n<< /Filter /FlateDecode /Length ");
        pdf.extend_from_slice(comp.len().to_string().as_bytes());
        pdf.extend_from_slice(b" >>\nstream\n");
        pdf.extend_from_slice(&comp);
        pdf.extend_from_slice(b"\nendstream\nendobj\n%%EOF");
        let text = extract_pdf_text(&pdf);
        assert!(text.contains("Hello"), "{text}");
        assert!(text.contains("flate"), "{text}");
    }
    #[test]
    fn dict_and_binary_streams_do_not_hang_or_leak() {
        // C1 regression: '<<' dicts and stray '>' must not hang.
        let content = b"BT << /Lang (en) >> BDC (MarkedText) Tj >> ET";
        let text = extract_pdf_text(&pdf_with_stream(content));
        assert!(text.contains("MarkedText"), "{text}");
        // DCTDecode (image) stream: skipped entirely, no garbage text.
        let mut img = Vec::new();
        img.extend_from_slice(b"%PDF-1.4\n1 0 obj\n<< /Filter /DCTDecode /Length 20 >>\nstream\n");
        img.extend_from_slice(b"\xff\xd8garbage (NotText) Tj >> more");
        img.extend_from_slice(b"\nendstream\nendobj\n");
        let text2 = extract_pdf_text(&img);
        assert!(!text2.contains("NotText"), "{text2}");
    }
    #[test]
    fn encrypted_pdf_yields_empty() {
        let mut pdf = pdf_with_stream(b"BT (Secret) Tj ET");
        pdf.extend_from_slice(b" trailer << /Encrypt 2 0 R >>");
        assert_eq!(extract_pdf_text(&pdf), "");
    }
    #[test]
    fn many_flate_streams_bounded_by_global_cap() {
        use std::io::Write;
        // Each stream yields ~120KB of text; 40 streams would produce
        // ~4.8MB uncapped — the global byte cap must stop near 2MB.
        let filler = "x".repeat(120_000);
        let content = format!("BT ({filler}) Tj ET");
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        enc.write_all(content.as_bytes()).unwrap();
        let comp = enc.finish().unwrap();
        let mut pdf = Vec::new();
        for _ in 0..40 {
            let mut one = Vec::new();
            one.extend_from_slice(b"%PDF-1.4\n1 0 obj\n<< /Filter /FlateDecode /Length ");
            one.extend_from_slice(comp.len().to_string().as_bytes());
            one.extend_from_slice(b" >>\nstream\n");
            one.extend_from_slice(&comp);
            one.extend_from_slice(b"\nendstream\nendobj\n");
            pdf.extend_from_slice(&one);
        }
        let text = extract_pdf_text(&pdf);
        assert!(
            text.len() <= 2_120_000,
            "global byte cap must bound output, got {}",
            text.len()
        );
        assert!(
            text.len() >= 2_000_000,
            "cap should actually engage: {}",
            text.len()
        );
    }
    #[test]
    fn mixed_filter_two_streams_anchor_to_own_dict() {
        use std::io::Write;
        // DCT stream first (must be skipped), then Flate text stream:
        // the second stream's filter must win over the first's.
        let mut pdf = Vec::new();
        pdf.extend_from_slice(b"%PDF-1.4\n1 0 obj\n<< /Filter /DCTDecode /Length 24 >>\nstream\n\xff\xd8garbage (NotText) Tj >>\nendstream\nendobj\n");
        let content = b"BT (RealText) Tj ET";
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(content).unwrap();
        let comp = enc.finish().unwrap();
        pdf.extend_from_slice(b"2 0 obj\n<< /Filter /FlateDecode /Length ");
        pdf.extend_from_slice(comp.len().to_string().as_bytes());
        pdf.extend_from_slice(b" >>\nstream\n");
        pdf.extend_from_slice(&comp);
        pdf.extend_from_slice(b"\nendstream\nendobj\n%%EOF");
        let text = extract_pdf_text(&pdf);
        assert!(text.contains("RealText"), "{text}");
        assert!(!text.contains("NotText"), "{text}");
    }
    #[test]
    fn literal_string_escapes() {
        let content: Vec<u8> = [
            b"BT (a ".as_slice(),
            &[92u8],
            b"120 b ".as_slice(),
            &[92u8],
            b"(c".as_slice(),
            &[92u8],
            b")) Tj ET".as_slice(),
        ]
        .concat();
        let text = extract_pdf_text(&pdf_with_stream(&content));
        assert!(text.contains("a P b (c)"), "{text}");
    }
}
