//! Tasks: a project's tasks, read live from the tracker that holds them. The
//! work is in `core::tasks` and its commands. This module only describes the
//! plugin's switch.

use crate::core::{PluginCategory, PluginManifest};

/// The id the plugin's on/off switch is stored under.
pub const PLUGIN_ID: &str = "tasks";

/// The manifest that describes the Tasks plugin to the Automatic plugin
/// registry. Called by `core::app_plugins::bundled_plugins()`.
///
/// The plugin adds a Tasks area to each project. Like Git, it applies to
/// every project while it is on, so it declares no project tool.
pub fn manifest() -> PluginManifest {
    PluginManifest {
        id: PLUGIN_ID.to_string(),
        name: "Tasks".to_string(),
        description: "See each project's Linear tasks in Automatic. Reads them with your own API key \
                      and can change their status. An agent can read the task you link its session to."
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
