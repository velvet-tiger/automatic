//! Replaces MCP server values that older versions wrote in plain text.
//!
//! Older versions wrote `env` and header values into every agent's config
//! file, and kept header values readable in the library. This runs when the
//! desktop app starts. It encrypts the stored headers, then syncs each
//! project and re-applies each agent's global config that uses a server with
//! such a value, so the files hold stubs instead.
//!
//! What is left to do is kept in a record file. Only what succeeded is taken
//! off it, so the next start tries the rest again. A read-only or archived
//! project stays on it and is never written: its turn comes at the first
//! start after the user allows writes to it. So does a project whose folder
//! is missing. Until then the project's
//! problems list shows its files (see [`super::plain_text_values`]).
//!
//! `mcp-serve` never runs this. It would wait on a keychain dialog nobody may
//! answer, and several of them starting together would race.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::core::mcp_literals::has_literal_value;
use crate::core::{self, env_crypto, Project};

const RECORD_FILE: &str = "mcp_plain_text_cleanup.json";

/// What the cleanup still has to do. An empty record means it is finished.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Remaining {
    /// Whether the library may hold a readable header value.
    headers: bool,
    /// Projects not rewritten yet, by the identifier the registry uses.
    projects: BTreeSet<String>,
    /// Agents whose global config is not rewritten yet, by their key in the
    /// global MCP state.
    agents: BTreeSet<String>,
}

impl Remaining {
    /// Everything there is on this machine, for the first run.
    fn everything() -> Result<Self, String> {
        Ok(Self {
            headers: true,
            projects: core::list_project_idents()?.into_iter().collect(),
            agents: core::global_mcp::load_global_mcp_state()?.agents.into_keys().collect(),
        })
    }

    fn is_empty(&self) -> bool {
        !self.headers && self.projects.is_empty() && self.agents.is_empty()
    }

    /// The saved record, or `None` when there is none yet. A record that
    /// cannot be parsed counts as none: doing the work again is safe, and
    /// skipping it is not.
    fn load() -> Result<Option<Self>, String> {
        let path = record_path()?;
        match std::fs::read_to_string(&path) {
            Ok(text) => Ok(serde_json::from_str(&text)
                .inspect_err(|e| eprintln!("[automatic] {} is not valid, so it is made again: {}", path.display(), e))
                .ok()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("Could not read {}: {}", path.display(), e)),
        }
    }

    fn save(&self) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| format!("Could not encode the cleanup record: {}", e))?;
        core::replace_via_temp(&record_path()?, &text)
    }
}

fn record_path() -> Result<PathBuf, String> {
    Ok(core::get_automatic_dir()?.join(RECORD_FILE))
}

/// Do what is left of the cleanup. Safe to run at every start: it does
/// nothing once the record is empty. Returns one line for each thing that
/// failed, which names the server, project or agent and never a value.
///
/// Writes the library, the files of writable projects and the agents' global
/// configs. Reads the encryption key, which can show a keychain dialog, so
/// only the desktop app calls it. When the key cannot be read, nothing is
/// changed.
///
/// Every start also closes the library's MCP server folder to other accounts.
pub fn replace_plain_text_values() -> Result<Vec<String>, String> {
    core::close_mcp_servers_dir_to_others()?;
    let mut remaining = match Remaining::load()? {
        Some(remaining) => remaining,
        None => {
            std::fs::create_dir_all(core::get_automatic_dir()?).map_err(|e| format!("Could not create Automatic's folder: {}", e))?;
            let everything = Remaining::everything()?;
            everything.save()?;
            everything
        }
    };
    if remaining.is_empty() {
        return Ok(Vec::new());
    }
    if library_needs_the_key()? {
        // Every step below needs the key. Without it each project would fail
        // on its own, after asking for it again.
        env_crypto::check_key_is_readable()?;
    }
    let servers = servers_with_values()?;
    let mut failures = Vec::new();

    if remaining.headers {
        let failed = encrypt_stored_headers()?;
        remaining.headers = !failed.is_empty();
        failures.extend(failed);
        remaining.save()?;
    }
    for ident in remaining.projects.clone() {
        match rewrite_project(&ident, &servers) {
            Ok(Rewrite::Done) => {
                remaining.projects.remove(&ident);
                remaining.save()?;
            }
            Ok(Rewrite::NotNow) => {}
            Err(e) => failures.push(e),
        }
    }
    for agent_id in remaining.agents.clone() {
        match rewrite_global_config(&agent_id, &servers) {
            Ok(()) => {
                remaining.agents.remove(&agent_id);
                remaining.save()?;
            }
            Err(e) => failures.push(e),
        }
    }
    Ok(failures)
}

/// The library config `name` as stored, with its values still encrypted.
pub(super) fn stored_config(name: &str) -> Result<(String, Value), String> {
    let path = core::get_mcp_servers_dir()?.join(format!("{}.json", name));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("Could not read the MCP server '{}': {}", name, e))?;
    // The parse error is not passed on, because it can quote the file.
    let config = serde_json::from_str(&text).map_err(|_| format!("The stored config of the MCP server '{}' is not valid JSON", name))?;
    Ok((text, config))
}

/// Whether any stored server may hold a value, encrypted or not. Reads no
/// key. The library encrypts empty and reference `env` values too, so this
/// says only that the key is needed, not which servers have a value.
fn library_needs_the_key() -> Result<bool, String> {
    Ok(core::list_mcp_server_configs()?
        .iter()
        .any(|name| stored_config(name).is_ok_and(|(_, config)| has_literal_value(&config))))
}

/// The library servers that have an `env` or header value of their own. A
/// server that cannot be read counts as having one, so the projects that use
/// it stay on the record. Their sync reports the server.
fn servers_with_values() -> Result<BTreeSet<String>, String> {
    let mut servers = BTreeSet::new();
    for name in core::list_mcp_server_configs()? {
        let open = core::read_mcp_server_config(&name)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .is_some_and(|config| !has_literal_value(&config));
        if !open {
            servers.insert(name);
        }
    }
    Ok(servers)
}

/// Encrypt each header value the library holds in plain text. Returns one
/// line for each server that failed.
fn encrypt_stored_headers() -> Result<Vec<String>, String> {
    let mut failures = Vec::new();
    for name in core::list_mcp_server_configs()? {
        // Held for one server at a time, and read again under the lock, so a
        // save from the window is never undone.
        let _writes = core::hold_library_writes();
        let converted = stored_config(&name).and_then(|(text, config)| {
            if env_crypto::has_plain_text_value(&config) {
                core::save_mcp_server_config(&name, &text)
                    .map_err(|e| format!("Could not encrypt the headers of the MCP server '{}': {}", name, e))?;
            }
            Ok(())
        });
        failures.extend(converted.err());
    }
    Ok(failures)
}

enum Rewrite {
    /// No file of the project holds a value from a sync any more, or the
    /// project is gone.
    Done,
    /// The project is read-only or archived here, or its folder is missing,
    /// as on a drive that is not connected.
    NotNow,
}

/// Sync the project `ident` and its worktrees when it uses one of `servers`.
fn rewrite_project(ident: &str, servers: &BTreeSet<String>) -> Result<Rewrite, String> {
    let _writes = core::hold_library_writes();
    if !core::list_project_idents()?.iter().any(|known| known == ident) {
        return Ok(Rewrite::Done);
    }
    let mut project: Project = core::read_project(ident).and_then(|raw| {
        serde_json::from_str(&raw).map_err(|e| {
            // The parse error can quote the file, so it stays in the log.
            eprintln!("[automatic] could not parse project '{}': {}", ident, e);
            format!("The settings of project '{}' could not be read", ident)
        })
    })?;
    // The server list is kept in the folder, so without the folder nothing
    // is known about the project's servers.
    if !project.directory.is_empty() && !std::path::Path::new(&project.directory).exists() {
        return Ok(Rewrite::NotNow);
    }
    let uses_one = project.mcp_servers.iter().any(|name| servers.contains(name));
    if !uses_one || project.directory.is_empty() || project.agents.is_empty() {
        return Ok(Rewrite::Done);
    }
    if project.is_read_only_here() || project.local_archived {
        return Ok(Rewrite::NotNow);
    }
    let name = project.name.clone();
    super::engine::sync_project_and_all_worktrees(&mut project)
        .map(|()| Rewrite::Done)
        .map_err(|e| format!("Project '{}' still has MCP values in plain text: {}", name, e))
}

/// Re-apply the global config of `agent_id`, and of its extra plans, when it
/// uses one of `servers`.
fn rewrite_global_config(agent_id: &str, servers: &BTreeSet<String>) -> Result<(), String> {
    let state = core::global_mcp::load_global_mcp_state()?;
    let Some(record) = state.agents.get(agent_id) else {
        return Ok(());
    };
    if !record.selected.iter().any(|name| servers.contains(name)) {
        return Ok(());
    }
    let failed = |e: String| format!("The global config of '{}' still has MCP values in plain text: {}", agent_id, e);
    let report = super::global_mcp::apply_global_mcp(agent_id, record.selected.clone()).map_err(failed)?;
    let plans: Vec<String> = report
        .plans
        .iter()
        .filter_map(|plan| plan.error.as_ref().map(|e| format!("{}: {}", plan.label, e)))
        .collect();
    if plans.is_empty() {
        return Ok(());
    }
    Err(failed(plans.join("; ")))
}
