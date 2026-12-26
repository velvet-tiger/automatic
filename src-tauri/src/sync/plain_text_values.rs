//! Finds agent config files that still hold an MCP server's `env` or header
//! value in plain text.
//!
//! Sync writes a stub for a server with such a value, so a file it wrote
//! holds none. Files written by an older version still do until the next
//! sync, and sync never touches a read-only or archived project. A worktree
//! whose branch tracks the file keeps the branch's copy too. This check finds
//! those files, and [`super::plain_text_removal`] cleans them when the user asks.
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

use super::drift::{PlainTextFile, ProjectProblem, ProjectProblemKind};
use super::helpers::{project_write_dir, refused_root_mcp_file};
use crate::agent::{self, Agent};
use crate::core::mcp_literals::holds_value_in_agent_file;
use crate::core::Project;

/// One agent's config in one folder, and the servers whose values it holds.
#[derive(Clone)]
pub(crate) struct PlainTextValues {
    /// The config file.
    pub file: PathBuf,
    /// The project folder or worktree the file is in.
    pub folder: PathBuf,
    /// The folder the agent's paths start from: `folder`, or the Silent mode
    /// folder in it.
    pub dir: PathBuf,
    pub in_worktree: bool,
    pub agent: &'static dyn Agent,
    /// Whether a sync of the project writes this agent's config in `dir`.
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
    let uses = |agent: &dyn Agent| project.agents.iter().any(|id| id == agent.id());
    agents.sort_by_key(|agent| !uses(*agent));
    let mut folders = vec![root.to_path_buf()];
    folders.extend(super::worktrees::worktrees_with_project_config(project));

    let mut found: Vec<PlainTextValues> = Vec::new();
    for folder in &folders {
        // Silent mode writes under its own folder, and the project root can
        // still hold what a sync wrote before the mode was turned on.
        let written = project_write_dir(folder, &project.mode);
        let dirs = if written == *folder { vec![folder.clone()] } else { vec![folder.clone(), written.clone()] };
        for dir in &dirs {
            for agent in &agents {
                for (file, servers) in values_in(*agent, dir, &names) {
                    if found.iter().all(|earlier| earlier.file != file) {
                        found.push(PlainTextValues {
                            file,
                            folder: folder.clone(),
                            dir: dir.clone(),
                            in_worktree: folder != root,
                            agent: *agent,
                            synced: uses(*agent) && *dir == written,
                            servers,
                        });
                    }
                }
            }
        }
    }
    found
}

/// The config files of `agent` in `dir` that hold a value of a server in
/// `names`, each with those servers.
fn values_in(agent: &dyn Agent, dir: &Path, names: &BTreeSet<String>) -> Vec<(PathBuf, Vec<String>)> {
    // The folder can be a cloned repository, so its files are checked first.
    if let Some(reason) = refused_root_mcp_file(agent, dir) {
        eprintln!("[automatic] problems: skipping the check for plain-text MCP values: {reason}");
        return Vec::new();
    }
    let mut servers: Vec<String> = agent
        .project_mcp_servers_on_disk(dir)
        .into_iter()
        .filter(|(name, entry)| names.contains(name) && holds_value_in_agent_file(entry))
        .map(|(name, _)| name)
        .collect();
    if servers.is_empty() {
        return Vec::new();
    }
    servers.sort();
    agent
        .project_mcp_files(dir)
        .into_iter()
        .map(|file| {
            let held = values_in_file(&file, &servers);
            (file, held)
        })
        .filter(|(_, held)| !held.is_empty())
        .collect()
}

/// Where agents keep their servers in a config file.
pub(super) const SERVER_MAPS: [&[&str]; 6] =
    [&["mcpServers"], &["servers"], &["context_servers"], &["mcp_servers"], &["mcp", "servers"], &["mcp"]];

/// The servers of `managed` whose values the agent config file at `path`
/// holds in plain text, sorted. A file that is missing or cannot be parsed
/// holds none.
pub(super) fn values_in_file(path: &Path, managed: &[String]) -> Vec<String> {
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

/// What the user must do about the values, one entry per step.
fn steps_to_remove(project: &Project) -> Vec<String> {
    let remove = if project.is_read_only_here() {
        "Automatic does not change a read-only project. Allow writes to it, then use the Remove values button here."
    } else if project.local_archived {
        "Automatic does not change an archived project. Unarchive it, then use the Remove values button here."
    } else {
        "Use the Remove values button on this problem in the project's page."
    };
    vec![
        remove.to_string(),
        "If a file was ever committed or shared, replace the keys it holds. Removing them from the file does not cancel them."
            .to_string(),
    ]
}

/// `file` as the user sees it: relative to the project folder when it is in it.
pub(super) fn shown_file(project: &Project, file: &Path) -> String {
    let root = Path::new(&project.directory);
    // Worktree paths are canonical, and the project's own may not be.
    let canonical = std::fs::canonicalize(root).ok();
    file.strip_prefix(root)
        .ok()
        .or_else(|| file.strip_prefix(canonical.as_deref()?).ok())
        .unwrap_or(file)
        .display()
        .to_string()
}

/// The problem for the files [`plain_text_values`] finds, or `None` when
/// there are none.
pub(super) fn plain_text_values_problem(project: &Project) -> Option<ProjectProblem> {
    let found = plain_text_values(project);
    if found.is_empty() {
        return None;
    }
    let agents: BTreeSet<String> = found.iter().map(|entry| entry.agent.label().to_string()).collect();
    let resources: BTreeSet<String> = found.iter().flat_map(|entry| entry.servers.clone()).collect();
    let resources: Vec<String> = resources.into_iter().collect();
    let files: Vec<PlainTextFile> = found
        .into_iter()
        .map(|entry| PlainTextFile {
            path: shown_file(project, &entry.file),
            servers: entry.servers,
            in_worktree: entry.in_worktree,
        })
        .collect();
    let one = files.len() == 1;
    Some(ProjectProblem {
        kind: ProjectProblemKind::McpValuesInPlainText,
        title: format!("MCP keys may be exposed in {} file{}", files.len(), if one { "" } else { "s" }),
        description: format!(
            "{} environment or header values of {} in plain text. The values may be keys.",
            if one { "An agent config file holds" } else { "Agent config files hold" },
            super::drift::code_list(&resources),
        ),
        solution: steps_to_remove(project),
        reference_url: None,
        agents: agents.into_iter().collect(),
        resources,
        files,
    })
}
