//! Removes the MCP server values that [`super::plain_text_values`] finds.
//!
//! A sync replaces the files it writes, and drops the servers it does not
//! know from them. So it runs only when every server in those files is one it
//! writes back. Every value it leaves is edited here, one server entry at a
//! time, and nothing else in the file changes.
//!
//! An entry goes only when the library holds the same server (see
//! [`super::entry_match`]). Any other may be the user's only copy.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::entry_match::{difference, Folders};
use super::helpers::{
    build_selected_servers, project_file_target, project_mcp_selection, project_write_refusal, read_project_text,
    ProjectMcpSelection,
};
use super::mcp_entry_edit::{edit_entry, parse_config, rendered_entry, Entry, Syntax};
use super::plain_text_cleanup::stored_config;
use super::plain_text_values::{
    config_dirs, entries_of, plain_text_values, server_maps, shown_file, values_in_root, PlainTextValues,
};
use crate::core::store_reads::StoreRead;
use crate::core::{self, Project};

/// What [`remove_plain_text_values`] did. Names files and servers, never a
/// value. Paths are as the problems list shows them.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct ValuesRemoval {
    /// Files that no longer hold a value.
    pub cleaned: Vec<String>,
    /// The changed files git tracks, whose change is not committed. A file
    /// that still holds another value can be one of them.
    pub to_commit: Vec<String>,
    /// Folders git could not be asked about, whose changed files may need a
    /// commit.
    pub commit_unknown: Vec<String>,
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
/// Syncs the project first when it uses the agent of one of the files and the
/// sync would drop no server the user added. An entry that is left becomes the
/// entry a sync would write when the project uses that agent and server, and is
/// removed otherwise. Those edits are never committed. Running it again changes nothing more.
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
    let entries = ReplacementEntries::for_project(&project);
    if before.iter().any(|entry| entry.synced) && entries.sync_keeps_every_server(&project) {
        if let Err(e) = super::engine::sync_project_and_all_worktrees(&mut project) {
            removal.problems.push(format!("The sync did not finish: {e}"));
        }
    }

    let mut reasons: BTreeMap<PathBuf, String> = BTreeMap::new();
    let mut edited_files: BTreeSet<PathBuf> = BTreeSet::new();
    for _ in 0..MAX_PASSES {
        let left = plain_text_values(&project);
        remember(&left);
        let mut changed = false;
        // A file that is no longer listed was cleaned through a link to it.
        reasons.clear();
        for found in &left {
            let reason = match edit_file(found, &entries) {
                Ok(edited) => {
                    if edited.written {
                        changed = true;
                        edited_files.insert(found.file.clone());
                    }
                    edited.skipped
                }
                Err(reason) => Some(reason),
            };
            reasons.extend(reason.map(|reason| (found.file.clone(), reason)));
        }
        if !changed {
            break;
        }
    }

    report_files(&project, listed.into_values().collect(), &reasons, &edited_files, &mut removal);
    Ok(removal)
}

fn read_project(ident: &str) -> Result<Project, String> {
    serde_json::from_str(&core::read_project(ident)?)
        // The parse error can quote the file.
        .map_err(|_| "The project's settings could not be read".to_string())
}

/// Sort the files in `listed` into cleaned and failed by reading each again,
/// and ask git which of the cleaned and `edited` ones need a commit.
fn report_files(
    project: &Project,
    listed: Vec<PlainTextValues>,
    reasons: &BTreeMap<PathBuf, String>,
    edited: &BTreeSet<PathBuf>,
    removal: &mut ValuesRemoval,
) {
    let mut changed: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
    for entry in listed {
        let path = shown_file(project, &entry.file);
        let left = reasons.get(&entry.file).cloned().map_or_else(|| still_held(&entry), |reason| Ok(Some(reason)));
        let is_clean = matches!(left, Ok(None));
        match left {
            Ok(None) => removal.cleaned.push(path),
            Ok(Some(reason)) | Err(reason) => removal.failed.push(FailedFile { path, reason }),
        }
        if is_clean || edited.contains(&entry.file) {
            changed.entry(entry.folder).or_default().push(entry.file);
        }
    }
    for (folder, files) in changed {
        match super::worktrees::files_to_commit(&folder, &files) {
            Ok(tracked) => removal.to_commit.extend(tracked.iter().map(|file| shown_file(project, file))),
            Err(e) => {
                eprintln!("[automatic] could not ask git about {}: {e}", folder.display());
                removal.commit_unknown.push(folder.display().to_string());
            }
        }
    }
}

/// Why the file of `entry` does not count as clean, or `None` when it does.
fn still_held(entry: &PlainTextValues) -> Result<Option<String>, String> {
    let Some(text) = read_project_text(&entry.folder, &entry.file)? else {
        return Ok(None);
    };
    let parsed = parse_config(&text, Syntax::of(&entry.file)).ok_or("Automatic can no longer read the file")?;
    let held = values_in_root(&parsed.root, &entry.servers);
    Ok((!held.is_empty()).then(|| format!("It still holds values for {}", super::drift::code_list(&held))))
}

/// What [`edit_file`] did with one file.
struct Edited {
    written: bool,
    /// Why at least one of the entries was left as it is.
    skipped: Option<String>,
}

/// Remove or replace the entries of `found` in its file. An entry that cannot
/// be edited does not stop the others.
fn edit_file(found: &PlainTextValues, entries: &ReplacementEntries) -> Result<Edited, String> {
    // A worktree can sit inside another project, which may be read-only.
    core::ensure_directory_writable(&found.folder.to_string_lossy())?;
    let original = read_project_text(&found.folder, &found.file)?.ok_or("The file is gone")?;
    let syntax = Syntax::of(&found.file);
    let root = parse_config(&original, syntax).ok_or("Automatic cannot read the file")?.root;
    let mut text = original.clone();
    let mut skipped = None;
    let servers: BTreeSet<&String> = found.servers.iter().collect();
    for name in servers {
        let edited = entries
            .replacement(found, &root, name)
            .and_then(|entry| edit_entry(&text, syntax, name, entry.as_ref()));
        match edited {
            Ok(edited) => text = edited,
            Err(reason) => skipped = Some(format!("`{name}`: {reason}")),
        }
    }
    let written = text != original;
    if written {
        replace_project_file(&found.folder, &found.file, &original, &text)?;
    }
    Ok(Edited { written, skipped })
}

/// Replace the content `original` of `path`, a file in `root`, with `text`
/// through a temporary file, so a failed write leaves the old file whole. A
/// link inside the project stays a link, and the file it leads to is
/// replaced. The permissions stay.
fn replace_project_file(root: &Path, path: &Path, original: &str, text: &str) -> Result<(), String> {
    use std::io::Write;

    if let Some(reason) = project_write_refusal(root, path) {
        return Err(format!("Refused to write {}: {reason}", path.display()));
    }
    // Resolved in full, so no link is left for the rename to follow.
    let target = project_file_target(root, path)?;
    let failed = |e: std::io::Error| format!("Failed to write {}: {e}", path.display());
    let permissions = std::fs::metadata(&target).map_err(failed)?.permissions();
    if permissions.readonly() {
        return Err("The file is write-protected".to_string());
    }
    let temp = core::unique_temp_path(&target);
    let replace = || -> Result<(), String> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&temp).map_err(failed)?;
        file.write_all(text.as_bytes()).map_err(failed)?;
        file.sync_all().map_err(failed)?;
        drop(file);
        std::fs::set_permissions(&temp, permissions).map_err(failed)?;
        if std::fs::read(&target).map_err(failed)? != original.as_bytes() {
            return Err("The file changed while Automatic was editing it".to_string());
        }
        std::fs::rename(&temp, &target).map_err(failed)
    };
    replace().inspect_err(|_| {
        // The error to report is the first one. The leftover holds no value.
        let _ = std::fs::remove_file(&temp);
    })
}

/// Decides what takes the place of an entry that holds a value.
struct ReplacementEntries {
    /// The servers in the library.
    library: Result<BTreeSet<String>, String>,
    /// The servers the project uses, with their library configs.
    selection: Result<ProjectMcpSelection, String>,
    project_folder: PathBuf,
}

impl ReplacementEntries {
    fn for_project(project: &Project) -> Self {
        Self {
            library: core::list_mcp_server_configs().map(|names| names.into_iter().collect()),
            selection: project_mcp_selection(project),
            project_folder: PathBuf::from(&project.directory),
        }
    }

    /// Whether every server in the files a sync of `project` rewrites is one
    /// the sync writes back. A server the user added by hand is not, and
    /// neither is one that differs from the library. A file that cannot be
    /// read as strict JSON or TOML could be lost whole, so it counts as no.
    fn sync_keeps_every_server(&self, project: &Project) -> bool {
        let Ok(selection) = &self.selection else {
            return false;
        };
        let agents: Vec<_> = project.agents.iter().filter_map(|id| crate::agent::from_id(id)).collect();
        config_dirs(project).iter().filter(|place| place.written_by_sync).all(|place| {
            let folders = Folders::new(&place.dir, &place.folder, &self.project_folder);
            agents.iter().flat_map(|agent| agent.project_mcp_files(&place.dir)).all(|file| {
                let text = match read_project_text(&place.dir, &file) {
                    Ok(Some(text)) => text,
                    Ok(None) => return true,
                    Err(_) => return false,
                };
                // An instruction file, such as WARP.md, holds no servers.
                if file.extension().is_some_and(|extension| extension == "md") {
                    return true;
                }
                let Some(parsed) = parse_config(&text, Syntax::of(&file)).filter(|parsed| parsed.strict) else {
                    return false;
                };
                let mut servers = server_maps(&parsed.root).filter_map(serde_json::Value::as_object).flatten();
                servers.all(|(name, entry)| {
                    // Z Code nests its servers one level down in `mcp`.
                    let is_nested_map = name == "servers" && parsed.root.pointer("/mcp/servers") == Some(entry);
                    is_nested_map
                        || name == "automatic"
                        || name == "nexus"
                        || crate::agent::is_automatic_stub(name, entry)
                        || (selection.names.contains(name)
                            && stored_config(name).is_ok_and(|(_, stored)| difference(entry, &stored, &folders).is_none()))
                })
            })
        })
    }

    /// The entry a sync would write for `name` in the file of `found`, or
    /// `None` when the entry must go. Fails when `root`, the parsed file, may
    /// hold the only copy of the server's config, because removing it would
    /// lose the server.
    fn replacement(&self, found: &PlainTextValues, root: &serde_json::Value, name: &str) -> Result<Option<Entry>, String> {
        let library = self.library.as_ref().map_err(Clone::clone)?;
        if !library.contains(name) {
            return Err("The server is not in your library, so this may be the only copy. \
                        Add it to the library, or remove it from the file yourself"
                .to_string());
        }
        let (_, stored) = stored_config(name)?;
        let folders = Folders::new(&found.dir, &found.folder, &self.project_folder);
        if let Some(what) = entries_of(root, name).find_map(|entry| difference(entry, &stored, &folders)) {
            return Err(format!(
                "The server is not the one in your library: {what}. Automatic left it, so check it and remove it yourself"
            ));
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
    if !prepared.contains_key(name) {
        return Ok(None);
    }
    let scratch = tempfile::tempdir().map_err(|e| format!("Could not make a temporary folder: {e}"))?;
    let written = found.agent.write_mcp_config(scratch.path(), &prepared)?;
    let path = Path::new(&written);
    let text = std::fs::read_to_string(path).map_err(|e| format!("Could not read the new entry: {e}"))?;
    // Without this a writer that spells the name in another way would make the
    // caller remove a server the project uses.
    rendered_entry(&text, Syntax::of(path), name)
        .map(Some)
        .ok_or_else(|| format!("Automatic could not write the new entry for {}", found.agent.label()))
}
