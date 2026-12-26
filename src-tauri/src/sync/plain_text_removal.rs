//! Removes the MCP server values that [`super::plain_text_values`] finds.
//!
//! A sync replaces the files it writes. It never writes the files of an agent
//! the project does not use, the root files of a Silent mode project, or a
//! file a worktree's branch tracks. Those are edited here, one server entry
//! at a time, and nothing else in them changes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::helpers::{
    build_selected_servers, project_mcp_selection, read_project_text, write_project_file, ProjectMcpSelection,
};
use super::mcp_entry_edit::{edit_entry, rendered_entry, Entry, Syntax};
use super::plain_text_values::{plain_text_values, shown_file, values_in_file, PlainTextValues};
use crate::core::store_reads::StoreRead;
use crate::core::{self, Project};

/// What [`remove_plain_text_values`] did. Names files and servers, never a
/// value. Paths are as the problems list shows them.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct ValuesRemoval {
    /// Files that no longer hold a value.
    pub cleaned: Vec<String>,
    /// The cleaned files git tracks, whose change is not committed.
    pub to_commit: Vec<String>,
    /// Files that still hold a value.
    pub failed: Vec<FailedFile>,
    /// Anything else that went wrong, one sentence each.
    pub problems: Vec<String>,
}

/// A file that still holds a value, and why.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct FailedFile {
    pub path: String,
    pub reason: String,
}

/// An edit can uncover a second copy of a server that the first one hid, as
/// in OpenCode's two files. So the check runs again, at most this often.
const MAX_PASSES: usize = 3;

/// Remove every plain-text MCP value the problems check finds for the project
/// `ident` and its worktrees. Refused for a read-only or archived project.
///
/// Syncs the project first when it uses the agent of one of the files. An
/// entry the sync left behind becomes the entry a sync would write when the
/// project uses that agent and server, and is removed otherwise. Those edits
/// are never committed. Running it again changes nothing more.
pub fn remove_plain_text_values(ident: &str) -> Result<ValuesRemoval, String> {
    let _writes = core::hold_library_writes();
    let mut project = read_project(ident)?;
    core::ensure_project_writable(&project)?;
    core::ensure_project_syncable(&project)?;

    let mut removal = ValuesRemoval::default();
    let mut listed: BTreeMap<PathBuf, PlainTextValues> = BTreeMap::new();
    let mut remember = |found: &[PlainTextValues]| {
        for entry in found {
            listed.entry(entry.file.clone()).or_insert_with(|| entry.clone()).servers.extend(entry.servers.clone());
        }
    };

    let before = plain_text_values(&project);
    remember(&before);
    if before.iter().any(|entry| entry.synced) {
        if let Err(e) = super::engine::sync_project_and_all_worktrees(&mut project) {
            removal.problems.push(format!("The sync did not finish: {e}"));
        }
    }

    let mut reasons: BTreeMap<PathBuf, String> = BTreeMap::new();
    let mut entries = ReplacementEntries::for_project(&project);
    for _ in 0..MAX_PASSES {
        let left = plain_text_values(&project);
        remember(&left);
        let mut changed = false;
        for found in &left {
            match edit_file(found, &mut entries) {
                Ok(edited) => {
                    changed |= edited.written;
                    if let Some(reason) = edited.skipped {
                        reasons.insert(found.file.clone(), reason);
                    }
                }
                Err(reason) => {
                    reasons.insert(found.file.clone(), reason);
                }
            }
        }
        if !changed {
            break;
        }
    }

    report_files(&project, listed.into_values().collect(), &reasons, &mut removal);
    Ok(removal)
}

fn read_project(ident: &str) -> Result<Project, String> {
    serde_json::from_str(&core::read_project(ident)?)
        // The parse error can quote the file.
        .map_err(|_| "The project's settings could not be read".to_string())
}

/// Sort the files in `listed` into cleaned and failed by reading each again,
/// and ask git which of the cleaned ones need a commit.
fn report_files(
    project: &Project,
    listed: Vec<PlainTextValues>,
    reasons: &BTreeMap<PathBuf, String>,
    removal: &mut ValuesRemoval,
) {
    let mut cleaned: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
    for entry in listed {
        let path = shown_file(project, &entry.file);
        let still_held = match read_project_text(&entry.folder, &entry.file) {
            Ok(_) => values_in_file(&entry.file, &entry.servers),
            Err(reason) => {
                removal.failed.push(FailedFile { path, reason });
                continue;
            }
        };
        if still_held.is_empty() {
            removal.cleaned.push(path);
            cleaned.entry(entry.folder).or_default().push(entry.file);
        } else {
            let reason = reasons
                .get(&entry.file)
                .cloned()
                .unwrap_or_else(|| format!("It still holds values for {}", super::drift::code_list(&still_held)));
            removal.failed.push(FailedFile { path, reason });
        }
    }
    for (folder, files) in cleaned {
        match super::worktrees::files_to_commit(&folder, &files) {
            Ok(tracked) => removal.to_commit.extend(tracked.iter().map(|file| shown_file(project, file))),
            Err(e) => {
                eprintln!("[automatic] could not ask git about {}: {e}", folder.display());
                removal.problems.push(format!(
                    "Automatic could not ask git whether the changed files in {} need a commit. Check them yourself.",
                    folder.display()
                ));
            }
        }
    }
}

/// What [`edit_file`] did with one file.
struct Edited {
    written: bool,
    /// Why at least one of the entries was left as it is.
    skipped: Option<String>,
}

/// Remove or replace the entries of `found` in its file. An entry that cannot
/// be edited does not stop the others.
fn edit_file(found: &PlainTextValues, entries: &mut ReplacementEntries) -> Result<Edited, String> {
    let original = read_project_text(&found.folder, &found.file)?.ok_or("The file is gone")?;
    let syntax = Syntax::of(&found.file);
    let mut text = original.clone();
    let mut skipped = None;
    let servers: BTreeSet<&String> = found.servers.iter().collect();
    for name in servers {
        let edited = entries
            .replacement(found, name)
            .and_then(|entry| edit_entry(&text, syntax, name, entry.as_ref()));
        match edited {
            Ok(edited) => text = edited,
            Err(reason) => skipped = Some(format!("`{name}`: {reason}")),
        }
    }
    let written = text != original;
    if written {
        write_project_file(&found.folder, &found.file, &text)?;
    }
    Ok(Edited { written, skipped })
}

/// Decides what takes the place of an entry that holds a value.
struct ReplacementEntries {
    /// The servers in the library.
    library: Result<BTreeSet<String>, String>,
    /// The servers the project uses, with their library configs.
    selection: Result<ProjectMcpSelection, String>,
}

impl ReplacementEntries {
    fn for_project(project: &Project) -> Self {
        Self {
            library: core::list_mcp_server_configs().map(|names| names.into_iter().collect()),
            selection: project_mcp_selection(project),
        }
    }

    /// The entry a sync would write for `name` in the file of `found`, or
    /// `None` when the entry must go. Fails when the file holds the only copy
    /// of the server's config, because removing it would lose the server.
    fn replacement(&mut self, found: &PlainTextValues, name: &str) -> Result<Option<Entry>, String> {
        let library = self.library.as_ref().map_err(Clone::clone)?;
        if !library.contains(name) {
            return Err("The server is not in your library, so this may be the only copy. \
                        Add it to the library, or remove it from the file yourself"
                .to_string());
        }
        if !found.synced {
            return Ok(None);
        }
        let selection = self.selection.as_ref().map_err(Clone::clone)?;
        if !selection.names.iter().any(|used| used == name) {
            return Ok(None);
        }
        synced_entry(found, name, selection)
    }
}

/// What the agent of `found` writes for the server `name`, or `None` when a
/// sync leaves the server out. The agent's own writer renders it, in a
/// temporary folder.
fn synced_entry(found: &PlainTextValues, name: &str, selection: &ProjectMcpSelection) -> Result<Option<Entry>, String> {
    let folder = found.folder.to_string_lossy();
    let mut servers = build_selected_servers("", &folder, &[name.to_string()], &selection.configs, StoreRead::Now)?;
    // Only the server itself, without the entry for Automatic.
    servers.retain(|server, _| server == name);
    if servers.is_empty() {
        return Ok(None);
    }
    let prepared = crate::agent::prepare_mcp_servers(found.agent, &servers, &found.dir);
    let scratch = tempfile::tempdir().map_err(|e| format!("Could not make a temporary folder: {e}"))?;
    let written = found.agent.write_mcp_config(scratch.path(), &prepared)?;
    let path = Path::new(&written);
    let text = std::fs::read_to_string(path).map_err(|e| format!("Could not read the new entry: {e}"))?;
    Ok(rendered_entry(&text, Syntax::of(path), name))
}
