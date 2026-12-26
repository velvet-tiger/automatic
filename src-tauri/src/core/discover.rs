use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use super::discover_data::{
    featured_community_path, read_featured_community_json, read_mcp_servers_json,
};

// ── MCP Server Discover ───────────────────────────────────────────────────────

/// A featured MCP server entry from the Discover catalogue.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct FeaturedMcpServer {
    pub slug: String,
    pub name: String,
    pub title: String,
    pub description: String,
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default)]
    pub classification: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository_url: Option<String>,
    /// Provider's setup guide, shown as "View setup documentation".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub docs_url: Option<String>,
    /// Remote transport config (SSE/HTTP), if supported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<serde_json::Value>,
    /// Local stdio/command config.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<serde_json::Value>,
    /// Authentication requirements.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<serde_json::Value>,
}

fn parse_featured_mcp_servers(json: &str) -> Result<Vec<FeaturedMcpServer>, String> {
    serde_json::from_str(json).map_err(|e| format!("Failed to parse featured MCP servers: {}", e))
}

/// List all featured MCP servers from the Discover catalogue.
/// When `query` is blank, returns all entries.
/// Otherwise, case-insensitive substring match across title, description,
/// provider, classification, and slug.
pub fn search_discover_mcp(query: &str) -> Result<String, String> {
    search_featured_mcp_json(&read_mcp_servers_json()?, query)
}

/// Parse catalogue JSON, filter it by `query`, and serialise the matches.
/// Kept free of file I/O so the round trip can be tested against the
/// bundled catalogue. Any catalogue field missing from `FeaturedMcpServer`
/// is dropped here, so the frontend never sees it.
fn search_featured_mcp_json(json: &str, query: &str) -> Result<String, String> {
    let servers = parse_featured_mcp_servers(json)?;
    let q = query.trim().to_lowercase();

    let filtered: Vec<&FeaturedMcpServer> = if q.is_empty() {
        servers.iter().collect()
    } else {
        servers
            .iter()
            .filter(|s| {
                s.title.to_lowercase().contains(&q)
                    || s.description.to_lowercase().contains(&q)
                    || s.provider.to_lowercase().contains(&q)
                    || s.classification.to_lowercase().contains(&q)
                    || s.slug.to_lowercase().contains(&q)
            })
            .collect()
    };

    serde_json::to_string(&filtered).map_err(|e| e.to_string())
}

// ── Featured Community ──────────────────────────────────────────────────────

const FEATURED_COMMUNITY_URL: &str = "https://tryautomatic.app/featured-community.json";
const FEATURED_COMMUNITY_MAX_AGE: Duration = Duration::from_secs(3600);

/// Return the featured community JSON, fetching from the remote endpoint if
/// the cached file is older than one hour.  Falls back to the on-disk cache
/// (or bundled seed data) when the network is unavailable.
pub async fn get_featured_community() -> Result<String, String> {
    let path = featured_community_path()?;

    // Check whether the cached file is still fresh.
    let needs_fetch = match path.metadata().and_then(|m| m.modified()) {
        Ok(modified) => {
            SystemTime::now()
                .duration_since(modified)
                .unwrap_or(Duration::MAX)
                > FEATURED_COMMUNITY_MAX_AGE
        }
        Err(_) => true, // file missing or unreadable — fetch
    };

    if needs_fetch {
        match fetch_featured_community_remote().await {
            Ok(json) => {
                // Validate the response is a JSON array before caching.
                if serde_json::from_str::<Vec<serde_json::Value>>(&json).is_ok() {
                    if let Err(e) = std::fs::write(&path, &json) {
                        eprintln!("[automatic] Failed to cache featured-community.json: {}", e);
                    }
                    return Ok(json);
                }
                eprintln!(
                    "[automatic] Remote featured-community.json is not a valid JSON array, using cache"
                );
            }
            Err(e) => {
                eprintln!(
                    "[automatic] Failed to fetch featured-community.json: {}, using cache",
                    e
                );
            }
        }
    }

    // Return the cached/seeded file.
    read_featured_community_json()
}

/// Fetch the featured community JSON from the remote endpoint.
async fn fetch_featured_community_remote() -> Result<String, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| format!("HTTP client error: {}", e))?;

    let resp = client
        .get(FEATURED_COMMUNITY_URL)
        .send()
        .await
        .map_err(|e| format!("Request failed: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }

    resp.text()
        .await
        .map_err(|e| format!("Failed to read response body: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUNDLED_CATALOGUE: &str = include_str!("../../assets/discover/featured-mcp-servers.json");

    fn search_bundled(query: &str) -> Vec<serde_json::Value> {
        let out = search_featured_mcp_json(BUNDLED_CATALOGUE, query).expect("search");
        serde_json::from_str(&out).expect("output is a JSON array")
    }

    fn entry<'a>(entries: &'a [serde_json::Value], slug: &str) -> &'a serde_json::Value {
        entries
            .iter()
            .find(|e| e["slug"] == slug)
            .unwrap_or_else(|| panic!("no '{slug}' entry in search output"))
    }

    #[test]
    fn search_output_keeps_docs_url() {
        let results = search_bundled("aikido");
        assert_eq!(
            entry(&results, "aikido-security")["docs_url"],
            "https://help.aikido.dev/ai-and-dev-tools/aikido-mcp"
        );
    }

    #[test]
    fn search_output_omits_null_or_missing_docs_url() {
        let json = r#"[
            {"slug":"a","name":"a","title":"A","description":"","provider":"p","docs_url":null},
            {"slug":"b","name":"b","title":"B","description":"","provider":"p"}
        ]"#;
        let out: Vec<serde_json::Value> =
            serde_json::from_str(&search_featured_mcp_json(json, "").unwrap()).unwrap();
        assert_eq!(out.len(), 2);
        for e in &out {
            assert!(e.get("docs_url").is_none(), "unexpected docs_url key in {e}");
        }
    }

    #[test]
    fn every_bundled_docs_url_reaches_the_output() {
        let raw: Vec<serde_json::Value> = serde_json::from_str(BUNDLED_CATALOGUE).unwrap();
        let results = search_bundled("");
        let with_docs: Vec<&serde_json::Value> =
            raw.iter().filter(|e| e["docs_url"].is_string()).collect();
        assert!(!with_docs.is_empty(), "catalogue has no docs_url entries");
        for source in with_docs {
            let slug = source["slug"].as_str().unwrap();
            assert_eq!(entry(&results, slug)["docs_url"], source["docs_url"], "slug {slug}");
        }
    }

    #[test]
    fn bundled_catalogue_has_no_companion_skill() {
        // Companion skills were removed: the install recorded a GitHub source
        // that did not match the download URL, so updates fetched from
        // somewhere else. Re-adding one needs a source kind that records the
        // real URL first.
        let raw: Vec<serde_json::Value> = serde_json::from_str(BUNDLED_CATALOGUE).unwrap();
        for e in &raw {
            assert!(e.get("companion_skill").is_none(), "companion_skill on {}", e["slug"]);
        }
    }

    #[test]
    fn bundled_catalogue_pins_mcp_server_git_past_ghsa_wmqp() {
        // mcp-server-git <= 2026.12.18 leaks git remote URL credentials on
        // promisor lazy-fetch errors (GHSA-wmqp-mjqx-wrvr). 2026.12.25 needs
        // Python >=3.11; without that pin, uvx on 3.10 resolves to a
        // vulnerable release.
        let raw: Vec<serde_json::Value> = serde_json::from_str(BUNDLED_CATALOGUE).unwrap();
        let git = entry(&raw, "modelcontextprotocol-git");
        assert_eq!(git["local"]["version"], "2026.12.25");
        assert_eq!(git["local"]["command"], "uvx");
        assert_eq!(
            git["local"]["args"],
            serde_json::json!(["--python", ">=3.11", "mcp-server-git>=2026.12.25"])
        );

        let filesystem = entry(&raw, "modelcontextprotocol-filesystem");
        assert_eq!(filesystem["local"]["version"], "2.6.0");
        assert_eq!(
            filesystem["local"]["command"],
            "npx -y @modelcontextprotocol/server-filesystem"
        );
    }
}
