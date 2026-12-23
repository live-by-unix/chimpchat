#![allow(clippy::field_reassign_with_default)]
//! Firecrawl v2 integration tests against a mock server.

use chimpchat::config::{ChimpConfig, FirecrawlConfig};
use chimpchat::firecrawl::Firecrawl;
use serde_json::json;
use std::sync::Arc;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn make_fc(base: &str) -> Arc<Firecrawl> {
    std::env::set_var("CHIMPCHAT_FC_TEST_KEY", "fc-key");
    let mut cfg = ChimpConfig::default();
    cfg.firecrawl = Some(FirecrawlConfig {
        api_key_credential: Some("env:CHIMPCHAT_FC_TEST_KEY".into()),
        env_vars: vec![],
        base_url: Some(base.into()),
        search_limit: Some(3),
        max_content_chars: Some(1000),
    });
    Firecrawl::from_config(&cfg).unwrap().unwrap()
}

#[tokio::test]
async fn search_v2_returns_results() {
    let server = MockServer::start().await;
    let body = json!({
        "success": true,
        "data": {
            "web": [
                {
                    "url": "https://example.com/a",
                    "title": "Example A",
                    "description": "desc a",
                    "markdown": "# Content A"
                },
                {
                    "url": "https://example.com/b",
                    "title": "Example B",
                    "description": "desc b"
                }
            ]
        }
    });
    Mock::given(method("POST"))
        .and(path("/v2/search"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&body))
        .mount(&server)
        .await;

    // base_url is the API root; the client appends /v2/search itself.
    let fc = make_fc(&server.uri());
    let results = fc.search("test query", 3, true).await.unwrap();
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].title, "Example A");
    assert_eq!(results[0].url, "https://example.com/a");
    assert_eq!(results[0].content.as_deref(), Some("# Content A"));
}

#[tokio::test]
async fn scrape_v2_returns_markdown() {
    let server = MockServer::start().await;
    let body = json!({
        "success": true,
        "data": {
            "markdown": "# Page content",
            "metadata": {"title": "My Page", "sourceURL": "https://example.com"}
        }
    });
    Mock::given(method("POST"))
        .and(path("/v2/scrape"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&body))
        .mount(&server)
        .await;

    let fc = make_fc(&server.uri());
    let (title, md) = fc.scrape("https://example.com").await.unwrap();
    assert_eq!(title, "My Page");
    assert!(md.contains("Page content"));
}

#[tokio::test]
async fn search_failure_surfaces_error() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v2/search"))
        .respond_with(ResponseTemplate::new(500).set_body_string("boom"))
        .mount(&server)
        .await;
    let fc = make_fc(&server.uri());
    let err = fc.search("q", 3, false).await.err().unwrap();
    assert!(err.to_string().contains("firecrawl"));
}

#[tokio::test]
async fn missing_key_disables_firecrawl() {
    let mut cfg = ChimpConfig::default();
    cfg.firecrawl = Some(FirecrawlConfig {
        api_key_credential: Some("env:CHIMPCHAT_FC_MISSING_XYZZY".into()),
        env_vars: vec![],
        base_url: None,
        search_limit: None,
        max_content_chars: None,
    });
    // Ensure var absent.
    std::env::remove_var("CHIMPCHAT_FC_MISSING_XYZZY");
    std::env::remove_var("FIRECRAWL_API_KEY");
    assert!(Firecrawl::from_config(&cfg).unwrap().is_none());
}
