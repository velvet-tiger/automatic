use crate::core::{PluginCategory, PluginManifest};

/// Return the manifest that describes the Git plugin to the Automatic
/// plugin registry. Called by `core::app_plugins::bundled_plugins()`.
///
/// The plugin adds a Git area to each project: the working tree, branches,
/// remotes, history, stashes and tags of the project's repository. It
/// declares no tool, skill, rule or MCP server. The engine lives in
/// `core::git_ops`, so the CLI can share it.
pub fn manifest() -> PluginManifest {
    PluginManifest {
        id: "git".to_string(),
        name: "Git".to_string(),
        description: "See each project's changes, branches, remotes, history, stashes and tags \
                      in a Git area."
            .to_string(),
        version: "1.0.0".to_string(),
        category: PluginCategory::Core,
        enabled_by_default: false,
        tool: None,
        skills: vec![],
        rules: vec![],
        mcp_servers: vec![],
    }
}
