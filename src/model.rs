use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SearchResult {
    pub url: String,
    pub title: String,
    pub snippet: String,
    /// Backend/engine that produced this hit, e.g. "searxng", "brave", "ddg-lite".
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published: Option<String>,
    /// Blake3 hash of the raw fetched content (hex-encoded), exposed as
    /// provenance when served from local cache. Absent for live
    /// web-backend results where no page fetch occurred.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
}

impl SearchResult {
    pub fn new(
        url: impl Into<String>,
        title: impl Into<String>,
        snippet: impl Into<String>,
        source: impl Into<String>,
    ) -> Self {
        Self {
            url: url.into(),
            title: title.into(),
            snippet: snippet.into(),
            source: source.into(),
            published: None,
            content_hash: None,
        }
    }

    /// Builder-style setter for optional content_hash provenance.
    pub fn with_content_hash(mut self, hash: impl Into<String>) -> Self {
        let h = hash.into();
        if !h.is_empty() {
            self.content_hash = Some(h);
        }
        self
    }
    pub fn domain(&self) -> String {
        crate::urlutil::domain_of(&self.url)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Category {
    #[default]
    General,
    Docs,
    Github,
    Papers,
    Packages,
}

impl Category {
    pub fn parse(s: Option<&str>) -> Self {
        match s.unwrap_or("general").to_ascii_lowercase().as_str() {
            "docs" | "documentation" => Self::Docs,
            "github" | "code" => Self::Github,
            "papers" | "paper" | "academic" => Self::Papers,
            "packages" | "package" => Self::Packages,
            _ => Self::General,
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            Category::General => "general",
            Category::Docs => "docs",
            Category::Github => "github",
            Category::Papers => "papers",
            Category::Packages => "packages",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Fast,
    /// Parallel deep fan-out with the planner capped at 2 subqueries.
    Balanced,
    Deep,
    /// Widest planner tier (≤4 subqueries).
    Research,
}

impl Mode {
    pub fn parse(s: Option<&str>) -> Self {
        match s.unwrap_or("fast").to_ascii_lowercase().as_str() {
            "deep" | "thorough" => Self::Deep,
            "balanced" => Self::Balanced,
            "research" => Self::Research,
            _ => Self::Fast,
        }
    }
}
