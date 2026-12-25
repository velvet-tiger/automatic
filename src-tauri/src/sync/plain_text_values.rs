//! Finds agent config files that still hold an MCP server's `env` or header
//! value in plain text.
//!
//! Sync writes a stub for a server with such a value, so a file it wrote
//! holds none. Files written by an older version still do until the next
//! sync, and sync never touches a read-only or archived project. A worktree
//! whose branch tracks the file keeps the branch's copy too. This check finds
//! those files, so the user can deal with them.
//!
//! An agent that was removed from a project with its files kept still has
//! them, and sync no longer writes them. So the files of every agent
//! Automatic knows are checked, for every server in the library.
//!
//! It reads names from the library and the files themselves. It needs no key,
//! and passes on names, never values.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::drift::{ProjectProblem, ProjectProblemKind};
use super::helpers::{project_write_dir, refused_root_mcp_file};
use crate::agent::{self, Agent};
use crate::core::mcp_literals::holds_value_in_agent_file;
use crate::core::Project;

/// One agent's config in one folder, and the servers whose values it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PlainTextValues {
    /// The config file.
    pub file: PathBuf,
    pub agent: String,
    /// Whether the project still uses the agent, so that a sync writes the file.
    pub synced: bool,
    /// Server names, sorted.
    pub servers: Vec<String>,
}

/// The config files of `project` and its worktrees that hold a plain-text
/// value for a server in the library or on the project's list. Any other
/// server is the user's own entry, so it does not count.
pub(crate) fn plain_text_values(project: &Project) -> Vec<PlainTextValues> {
    let root = Path::new(&project.directory);
    if project.directory.is_empty() || !root.exists() {
        return Vec::new();
    }
    let mut names: BTreeSet<String> = project.mcp_servers.iter().cloned().collect();
    match crate::core::list_mcp_server_configs() {
        Ok(library) => names.extend(library),
        Err(e) => eprintln!("[automatic] problems: checking only the project's own MCP servers: {e}"),
    }
    if names.is_empty() {
        return Vec::new();
    }
    // Two agents can share a file, which is reported once. The project's own
    // agents come first, so it is reported for one that syncs it.
    let mut agents = agent::all();
    let is_synced = |agent: &dyn Agent| project.agents.iter().any(|id| id == agent.id());
    agents.sort_by_key(|agent| !is_synced(*agent));
    let mut folders = vec![root.to_path_buf()];
    folders.extend(super::worktrees::worktrees_with_project_config(project));

    let mut found: Vec<PlainTextValues> = Vec::new();
    for folder in &folders {
        // Silent mode writes under its own folder, and the project root can
        // still hold what a sync wrote before the mode was turned on.
        let written = project_write_dir(folder, &project.mode);
        let dirs = if written == *folder { vec![written] } else { vec![folder.clone(), written] };
        for dir in &dirs {
            for agent in &agents {
                let Some((file, servers)) = values_in(*agent, dir, &names) else { continue };
                if found.iter().all(|earlier| earlier.file != file) {
                    found.push(PlainTextValues {
                        file,
                        agent: agent.label().to_string(),
                        synced: is_synced(*agent),
                        servers,
                    });
                }
            }
        }
    }
    found
}

/// The config file of `agent` in `dir` and the servers of `names` whose values
/// it holds, or `None` when it holds no value.
fn values_in(agent: &dyn Agent, dir: &Path, names: &BTreeSet<String>) -> Option<(PathBuf, Vec<String>)> {
    // The folder can be a cloned repository, so its files are checked first.
    if let Some(reason) = refused_root_mcp_file(agent, dir) {
        eprintln!("[automatic] problems: skipping the check for plain-text MCP values: {reason}");
        return None;
    }
    let mut servers: Vec<String> = agent
        .project_mcp_servers_on_disk(dir)
        .into_iter()
        .filter(|(name, entry)| names.contains(name) && holds_value_in_agent_file(entry))
        .map(|(name, _)| name)
        .collect();
    if servers.is_empty() {
        return None;
    }
    servers.sort();
    let file = agent
        .mcp_merge_inputs(dir)
        .into_iter()
        .chain(agent.owned_config_paths(dir))
        .find(|path| path.is_file())
        .unwrap_or_else(|| dir.to_path_buf());
    Some((file, servers))
}

/// Where agents keep their servers in a user-level config file.
const SERVER_MAPS: [&[&str]; 6] =
    [&["mcpServers"], &["servers"], &["context_servers"], &["mcp_servers"], &["mcp", "servers"], &["mcp"]];

/// The servers of `managed` whose values the user-level config file at `path`
/// holds in plain text, sorted. A file that is missing or cannot be parsed
/// holds none.
pub(super) fn values_in_global_file(path: &Path, managed: &[String]) -> Vec<String> {
    let Some(text) = agent::read_discovery_file(path) else {
        return Vec::new();
    };
    let is_toml = path.extension().is_some_and(|extension| extension == "toml");
    let root: Option<Value> = if is_toml { toml::from_str(&text).ok() } else { serde_json::from_str(&text).ok() };
    let Some(root) = root else {
        return Vec::new();
    };
    let maps = SERVER_MAPS.iter().filter_map(|keys| keys.iter().try_fold(&root, |node, key| node.get(key)));
    let found: BTreeSet<&String> = maps
        .flat_map(|servers| managed.iter().filter(|name| servers.get(name.as_str()).is_some_and(holds_value_in_agent_file)))
        .collect();
    found.into_iter().cloned().collect()
}

/// What to tell the user about the files in `found`: one line for each, and
/// then what to do.
fn steps_to_remove(project: &Project, found: &[PlainTextValues]) -> Vec<String> {
    let root = Path::new(&project.directory);
    let mut steps: Vec<String> = found
        .iter()
        .map(|entry| {
            let file = entry.file.strip_prefix(root).unwrap_or(&entry.file);
            format!("`{}` holds values for {}.", file.display(), super::drift::code_list(&entry.servers))
        })
        .collect();
    if found.iter().any(|entry| entry.synced) {
        steps.push(
            if project.is_read_only_here() {
                "Automatic does not change a read-only project. Allow writes to it and sync, or delete the values from the file yourself."
            } else if project.local_archived {
                "Automatic does not change an archived project. Unarchive it and sync, or delete the values from the file yourself."
            } else {
                "Sync the project. If a file is still listed afterwards, git tracks it on that branch: remove the values there and commit."
            }
            .to_string(),
        );
    }
    let not_synced: BTreeSet<&str> =
        found.iter().filter(|entry| !entry.synced).map(|entry| entry.agent.as_str()).collect();
    for agent in not_synced {
        steps.push(format!(
            "This project does not use {agent}, so sync does not change its file. Delete the values from the file, or delete the file if you do not need it."
        ));
    }
    steps.push("If a file was ever committed or shared, replace the keys it holds.".to_string());
    steps
}

/// The problem for the files [`plain_text_values`] finds, or `None` when
/// there are none.
pub(super) fn plain_text_values_problem(project: &Project) -> Option<ProjectProblem> {
    let found = plain_text_values(project);
    if found.is_empty() {
        return None;
    }
    let solution = steps_to_remove(project, &found);

    let mut agents: Vec<String> = found.iter().map(|entry| entry.agent.clone()).collect();
    agents.sort();
    agents.dedup();
    let mut resources: Vec<String> = found.into_iter().flat_map(|entry| entry.servers).collect();
    resources.sort();
    resources.dedup();
    Some(ProjectProblem {
        kind: ProjectProblemKind::McpValuesInPlainText,
        title: "MCP server values in plain text".to_string(),
        description: "These agent config files hold environment or header values of MCP servers in plain text. \
                      They can be keys. Automatic now writes only the server's name and adds the values when \
                      the agent starts the server."
            .to_string(),
        solution,
        reference_url: None,
        agents,
        resources,
    })
}
