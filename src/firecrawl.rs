//! Firecrawl v2 integration: web search and page scraping.
//!
//! Uses the current v2 API (`https://api.firecrawl.dev/v2`). Results are
//! returned to the model with explicit source attribution; the model is
//! instructed to distinguish sourced facts from its own reasoning.

use crate::credentials;
use crate::errors::{ChimpError, Result};
use crate::providers::{HttpClient, ToolSpec};
use crate::tools::{arg_str, ToolContext, ToolOutput};
use serde_json::{json, Value};
use std::sync::Arc;

pub struct Firecrawl {
    http: HttpClient,
    base_url: String,
    api_key: String,
    search_limit: u32,
    max_content_chars: usize,
}

pub struct SearchResult {
    pub title: String,
    pub url: String,
    pub description: String,
    pub content: Option<String>,
}

impl Firecrawl {
    pub fn from_config(cfg: &crate::config::ChimpConfig) -> Result<Option<Arc<Self>>> {
        let Some(fc) = &cfg.firecrawl else {
            return Ok(None);
        };
        let key = credentials::resolve_credential(fc.api_key_credential.as_deref(), &fc.env_vars)?
            .or_else(|| std::env::var("FIRECRAWL_API_KEY").ok())
            .filter(|k| !k.is_empty());
        let Some(api_key) = key else {
            tracing::info!("firecrawl configured but no API key found; web tools disabled");
            return Ok(None);
        };
        let http = HttpClient::new(60)?;
        Ok(Some(Arc::new(Self {
            http,
            base_url: fc.resolved_base_url().trim_end_matches('/').to_string(),
            api_key,
            search_limit: fc.search_limit.unwrap_or(5).clamp(1, 20),
            max_content_chars: fc.max_content_chars.unwrap_or(4000),
        })))
    }

    fn authed(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        req.bearer_auth(&self.api_key)
    }

    /// POST /v2/search — returns web results, optionally with scraped
    /// markdown content.
    pub async fn search(
        &self,
        query: &str,
        limit: u32,
        with_content: bool,
    ) -> Result<Vec<SearchResult>> {
        let mut body = json!({
            "query": query,
            "limit": limit.clamp(1, 20),
        });
        if with_content {
            body["scrapeOptions"] = json!({
                "formats": [{"type": "markdown"}],
                "onlyMainContent": true,
            });
        }
        let resp = self
            .authed(
                self.http
                    .client
                    .post(format!("{}/v2/search", self.base_url)),
            )
            .json(&body)
            .send()
            .await
            .map_err(|e| ChimpError::Network(format!("firecrawl search: {e}")))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(ChimpError::provider(
                "firecrawl",
                format!(
                    "HTTP {}: {}",
                    status,
                    text.chars().take(300).collect::<String>()
                ),
            ));
        }
        let v: Value = serde_json::from_str(&text)
            .map_err(|e| ChimpError::provider("firecrawl", format!("bad JSON: {e}")))?;
        if v.get("success").and_then(|s| s.as_bool()) == Some(false) {
            return Err(ChimpError::provider(
                "firecrawl",
                v.pointer("/error")
                    .and_then(|e| e.as_str())
                    .unwrap_or("search failed")
                    .to_string(),
            ));
        }
        let mut results = Vec::new();
        if let Some(web) = v.pointer("/data/web").and_then(|w| w.as_array()) {
            for item in web {
                let url = item
                    .get("url")
                    .and_then(|u| u.as_str())
                    .unwrap_or("")
                    .to_string();
                if url.is_empty() {
                    continue;
                }
                let content = item
                    .pointer("/markdown")
                    .and_then(|m| m.as_str())
                    .map(|s| s.chars().take(self.max_content_chars).collect::<String>());
                results.push(SearchResult {
                    title: item
                        .get("title")
                        .and_then(|t| t.as_str())
                        .unwrap_or("")
                        .to_string(),
                    url,
                    description: item
                        .get("description")
                        .and_then(|d| d.as_str())
                        .unwrap_or("")
                        .to_string(),
                    content,
                });
            }
        }
        Ok(results)
    }

    /// POST /v2/scrape — fetch a single page as markdown.
    pub async fn scrape(&self, url: &str) -> Result<(String, String)> {
        // (title, markdown)
        let body = json!({
            "url": url,
            "formats": [{"type": "markdown"}],
            "onlyMainContent": true,
        });
        let resp = self
            .authed(
                self.http
                    .client
                    .post(format!("{}/v2/scrape", self.base_url)),
            )
            .json(&body)
            .send()
            .await
            .map_err(|e| ChimpError::Network(format!("firecrawl scrape: {e}")))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(ChimpError::provider(
                "firecrawl",
                format!(
                    "HTTP {}: {}",
                    status,
                    text.chars().take(300).collect::<String>()
                ),
            ));
        }
        let v: Value = serde_json::from_str(&text)
            .map_err(|e| ChimpError::provider("firecrawl", format!("bad JSON: {e}")))?;
        if v.get("success").and_then(|s| s.as_bool()) == Some(false) {
            return Err(ChimpError::provider(
                "firecrawl",
                v.pointer("/error")
                    .and_then(|e| e.as_str())
                    .unwrap_or("scrape failed")
                    .to_string(),
            ));
        }
        let data = v.get("data").cloned().unwrap_or(json!({}));
        let title = data
            .pointer("/metadata/title")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .to_string();
        let markdown = data
            .get("markdown")
            .and_then(|m| m.as_str())
            .unwrap_or("")
            .chars()
            .take(self.max_content_chars)
            .collect::<String>();
        Ok((title, markdown))
    }
}

pub fn web_search_spec() -> ToolSpec {
    ToolSpec {
        name: "web_search".into(),
        description: "Search the web via Firecrawl. Returns titles, URLs, descriptions, \
                      and optionally page content. Always cite sources with URLs."
            .into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "query": {"type": "string"},
                "include_content": {"type": "boolean", "default": true,
                    "description": "Include scraped page content (slower, more tokens)"}
            },
            "required": ["query"]
        }),
    }
}

pub fn scrape_url_spec() -> ToolSpec {
    ToolSpec {
        name: "scrape_url".into(),
        description: "Fetch a single URL and return its main content as markdown.".into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "url": {"type": "string"}
            },
            "required": ["url"]
        }),
    }
}

pub async fn web_search(ctx: &ToolContext, args: &Value) -> Result<ToolOutput> {
    let fc = ctx
        .firecrawl
        .as_ref()
        .ok_or_else(|| ChimpError::Tool("Firecrawl is not configured".into()))?;
    let query = arg_str(args, "query")?;
    let include_content = args
        .get("include_content")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let results = fc.search(query, fc.search_limit, include_content).await?;
    if results.is_empty() {
        return Ok(ToolOutput::ok("no results found"));
    }
    let mut out = String::new();
    for (i, r) in results.iter().enumerate() {
        out.push_str(&format!("[{}] {}\nURL: {}\n", i + 1, r.title, r.url));
        if !r.description.is_empty() {
            out.push_str(&format!("{}\n", r.description));
        }
        if let Some(c) = &r.content {
            out.push_str(&format!("Content:\n{}\n", c));
        }
        out.push('\n');
    }
    out.push_str("Cite these sources by URL when using this information.");
    Ok(ToolOutput::ok(out))
}

pub async fn scrape_url(ctx: &ToolContext, args: &Value) -> Result<ToolOutput> {
    let fc = ctx
        .firecrawl
        .as_ref()
        .ok_or_else(|| ChimpError::Tool("Firecrawl is not configured".into()))?;
    let url = arg_str(args, "url")?;
    // Basic SSRF-ish guard: only http(s).
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Ok(ToolOutput::err("url must start with http:// or https://"));
    }
    let (title, md) = fc.scrape(url).await?;
    let mut out = format!("Title: {title}\nURL: {url}\n\n{md}");
    if out.len() > ctx.max_output_chars {
        out = crate::tools::truncate_output(&out, ctx.max_output_chars);
    }
    Ok(ToolOutput::ok(out))
}
