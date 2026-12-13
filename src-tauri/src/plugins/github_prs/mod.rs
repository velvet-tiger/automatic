use crate::core::{PluginCategory, PluginManifest};

/// Return the manifest that describes the Pull Requests plugin to the
/// Automatic plugin registry. Called by `core::app_plugins::bundled_plugins()`.
///
/// The plugin adds a Pull Requests page under Tools: an inbox of the open
/// github.com pull requests that involve the signed-in user, with review,
/// merge and "Review with agent". It declares no tool, skill, rule or MCP
/// server. The engine lives in `core::github`, so the CLI can share it.
pub fn manifest() -> PluginManifest {
    PluginManifest {
        id: "github_prs".to_string(),
        name: "Pull Requests".to_string(),
        description: "See the open GitHub pull requests that involve you, review and merge them, \
                      or ask an agent to review one in a new worktree."
            .to_string(),
        version: "1.0.0".to_string(),
        category: PluginCategory::Integrations,
        enabled_by_default: false,
        tool: None,
        skills: vec![],
        rules: vec![],
        mcp_servers: vec![],
    }
}
