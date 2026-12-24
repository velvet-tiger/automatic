//! Finds agent config files that still hold an MCP server's `env` or header
//! value in plain text.
//!
//! Sync writes a stub for a server with such a value, so a file it wrote
//! holds none. Files written by an older version still do until the next
//! sync, and sync never touches a read-only or archived project. A worktree
//! whose branch tracks the file keeps the branch's copy too. This check finds
//! those files, so the user can deal with them.
//!
//! It reads the files only. It needs no key, reads nothing from the library,
//! and passes on names, never values.

use std::path::{Path, PathBuf};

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
    /// Server names, sorted.
    pub servers: Vec<String>,
}

/// The config files of `project` and its worktrees that hold a plain-text
/// value for a server the project lists. A server the project does not list
/// is the user's own entry, so it does not count.
pub(crate) fn plain_text_values(project: &Project) -> Vec<PlainTextValues> {
    let root = Path::new(&project.directory);
    if project.directory.is_empty() || project.mcp_servers.is_empty() || !root.exists() {
        return Vec::new();
    }
    let mut folders = vec![root.to_path_buf()];
    folders.extend(super::worktrees::worktrees_with_project_config(project));

    let mut found: Vec<PlainTextValues> = Vec::new();
    for folder in &folders {
        // Silent mode writes under its own folder, and the project root can
        // still hold what a sync wrote before the mode was turned on.
        let written = project_write_dir(folder, &project.mode);
        let dirs = if written == *folder { vec![written] } else { vec![folder.clone(), written] };
        for dir in &dirs {
            for agent in project.agents.iter().filter_map(|id| agent::from_id(id)) {
                // Two agents can share a file. It is reported once.
                if let Some(entry) = values_in(agent, dir, project).filter(|e| found.iter().all(|f| f.file != e.file)) {
                    found.push(entry);
                }
            }
        }
    }
    found
}

/// What `agent`'s config in `dir` holds, or `None` when it holds no value.
fn values_in(agent: &dyn Agent, dir: &Path, project: &Project) -> Option<PlainTextValues> {
    // The folder can be a cloned repository, so its files are checked first.
    if let Some(reason) = refused_root_mcp_file(agent, dir) {
        eprintln!("[automatic] problems: skipping the check for plain-text MCP values: {reason}");
        return None;
    }
    let mut servers: Vec<String> = agent
        .project_mcp_servers_on_disk(dir)
        .into_iter()
        .filter(|(name, entry)| project.mcp_servers.contains(name) && holds_value_in_agent_file(entry))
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
    Some(PlainTextValues { file, agent: agent.label().to_string(), servers })
}

/// The problem for the files [`plain_text_values`] finds, or `None` when
/// there are none.
pub(super) fn plain_text_values_problem(project: &Project) -> Option<ProjectProblem> {
    let found = plain_text_values(project);
    if found.is_empty() {
        return None;
    }
    let root = Path::new(&project.directory);
    let mut solution: Vec<String> = found
        .iter()
        .map(|entry| {
            let file = entry.file.strip_prefix(root).unwrap_or(&entry.file);
            format!("`{}` holds values for {}.", file.display(), super::drift::code_list(&entry.servers))
        })
        .collect();
    solution.push(
        if project.is_read_only_here() {
            "Automatic does not change a read-only project. Allow writes to it and sync, or delete the values from the file yourself."
        } else if project.local_archived {
            "Automatic does not change an archived project. Unarchive it and sync, or delete the values from the file yourself."
        } else {
            "Sync the project. If a file is still listed afterwards, git tracks it on that branch: remove the values there and commit."
        }
        .to_string(),
    );
    solution.push("If a file was ever committed or shared, replace the keys it holds.".to_string());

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
