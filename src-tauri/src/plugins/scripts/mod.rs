//! Scripts: the commands of a project that run once and end, such as
//! `make check`. Dev Servers holds the ones that keep running.
//!
//! A project's list has two parts. *Saved* scripts are the user's own and
//! live on this machine only (see `registry`). *Found* scripts are read from
//! the project's files each time (see `found`), so they are never stale.

pub mod commands;
mod found;
mod list;
pub(crate) mod registry;
mod types;

pub use list::{agent_folder, agent_script_list, script_list};
pub use types::{SavedScript, ScriptDraft, ScriptEntry, ScriptList, ScriptOrigin};

use crate::core::{PluginCategory, PluginManifest};

/// The id the plugin's on/off switch is stored under.
pub const PLUGIN_ID: &str = "scripts";

/// The manifest that describes the Scripts plugin to the Automatic plugin
/// registry. Called by `core::app_plugins::bundled_plugins()`.
///
/// The plugin adds a Scripts area to each project and a Scripts chip to
/// agent sessions, and lets agents list the scripts. Like Git, it applies to
/// every project while it is on, so it declares no project tool.
pub fn manifest() -> PluginManifest {
    PluginManifest {
        id: PLUGIN_ID.to_string(),
        name: "Scripts".to_string(),
        description: "Keep each project's commands in one list and run them in the terminal. \
                      Finds npm scripts, make targets and similar on its own, and lets agents see the list."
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
