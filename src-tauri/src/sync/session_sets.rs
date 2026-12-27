//! Session sets: the folder of a session that works on several repositories
//! of a project folder that is not a repository itself.
//!
//! A set is `<project>/.automatic/worktrees/.sets/<name>/`, named after the
//! session's branch. It holds one linked worktree per repository, each in a
//! folder with the repository's name and each on that branch, and a copy of
//! the project's agent config, so an agent started in it works as it does in
//! the project folder. More repositories can be added later.
//!
//! The worktrees are ordinary session worktrees ([`super::worktrees`]), with
//! the same checks before one is removed. The set folder itself is in no
//! repository, so git cannot tell what the user or an agent wrote there.
//! [`SET_RECORD`] keeps the content Automatic left, and the folder is only
//! removed while it holds nothing else.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::engine::{instruction_targets, sync_to_directory};
use super::helpers::{project_write_refusal, read_project_text, write_project_file};
use super::worktrees::{check_out_at, clear_ds_store_folder, files_at, remove_session_worktree, worktree_folder_name, SessionPlace};
use crate::core::{self, Project};

/// The file in a set that lists the files Automatic wrote there, each with
/// what it held. It only ever decides which files in the set may go with it.
const SET_RECORD: &str = ".automatic-set.json";

/// How many files that keep a set are named to the user.
const MAX_NAMED_FILES: usize = 3;

/// One repository of a new set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedSetRepository {
    /// The repository's folder name in the project folder and in the set.
    pub name: String,
    /// Its worktree, as a canonical path.
    pub folder: String,
    /// As for [`super::CreatedWorktree::start_branch`].
    pub start_branch: Option<String>,
}

/// A set [`create_session_set`] made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedSet {
    /// The set folder, as a canonical path. The agent runs here.
    pub folder: String,
    /// The branch of every worktree in it.
    pub branch: String,
    pub repositories: Vec<CreatedSetRepository>,
    /// Steps that did not work. The set is usable, but the user should know.
    pub warnings: Vec<String>,
}

/// What a set folder holds that Automatic wrote: the content of each file
/// ([`content_of`]) by its path in the set, with `/` separators.
#[derive(Debug, Default, Serialize, Deserialize)]
struct SetRecord {
    files: BTreeMap<String, String>,
}

/// Make a session set of `project` on the new branch `branch`, with a
/// worktree of each of `repositories`, and copy the project's agent config
/// into it. Each branch starts where a single session worktree's does.
///
/// All or nothing: when one worktree cannot be made, those made before it
/// are removed again unless they hold work, and the error names what is
/// kept. Refused for no repositories, a repository named twice, a set that
/// exists, and whatever [`super::create_session_worktree`] refuses.
pub fn create_session_set(project: &Project, repositories: &[String], branch: &str) -> Result<CreatedSet, String> {
    let root = project_root(project)?;
    let set = set_folder(&root, branch.trim())?;
    if fs::symlink_metadata(&set).is_ok() {
        return Err(format!("{} already exists. Choose another branch name.", set.display()));
    }
    refuse_linked_place(&set)?;
    let (made, mut warnings) = check_out_all(project, repositories, branch).inspect_err(|_| remove_if_empty(&set))?;
    let set = canonical(&set)?;
    warnings.extend(write_config(project, &root, &set, true));
    Ok(CreatedSet {
        folder: set.to_string_lossy().into_owned(),
        branch: branch.trim().to_string(),
        repositories: made,
        warnings,
    })
}

/// Add a worktree of each of `repositories` to the set `set` of `project`,
/// whose branch is `branch`. All or nothing, as [`create_session_set`] is.
/// Refused when the set is gone or does not belong to that branch.
pub fn add_to_session_set(project: &Project, set: &Path, branch: &str, repositories: &[String]) -> Result<CreatedSet, String> {
    let root = project_root(project)?;
    let set = session_set_of(&root, set)?;
    if set != set_folder(&root, branch)? {
        return Err(format!("{} is not the session folder of branch {}", set.display(), branch));
    }
    let (repositories, warnings) = check_out_all(project, repositories, branch)?;
    Ok(CreatedSet { folder: set.to_string_lossy().into_owned(), branch: branch.to_string(), repositories, warnings })
}

/// Take back `created`, a set [`create_session_set`] made that no session
/// has used, because a later step failed. What holds work is kept. Returns
/// what is left, as sentences for the user.
pub fn undo_session_set(project: &Project, created: &CreatedSet) -> Vec<String> {
    let mut left = undo_added_repositories(project, created);
    let set = Path::new(&created.folder);
    if created.repositories.iter().all(|repository| fs::symlink_metadata(&repository.folder).is_err()) {
        match remove_session_set_folder(project, set) {
            Ok(SetFolderRemoval::Removed) => {}
            Ok(SetFolderRemoval::Kept { .. }) => left.push(format!("The folder {} was kept, because it holds other files", set.display())),
            Err(e) => left.push(format!("The folder {} was not removed: {}", set.display(), e)),
        }
    }
    left
}

/// Take back the worktrees `created` lists, which [`add_to_session_set`]
/// added, and leave the rest of the set. As [`undo_session_set`] otherwise.
pub fn undo_added_repositories(project: &Project, created: &CreatedSet) -> Vec<String> {
    undo_checkouts(project, &created.repositories, &created.branch)
}

/// The names of the repositories that have a worktree in the set `set` of the
/// project folder `project_dir`, whether or not a session lists them.
pub fn worktrees_in_set(project_dir: &Path, set: &Path) -> Result<Vec<String>, String> {
    let root = canonical(project_dir)?;
    let set = session_set_of(&root, set)?;
    let failed = |e| format!("Cannot list {}: {}", set.display(), e);
    let mut names = Vec::new();
    for entry in fs::read_dir(&set).map_err(failed)? {
        let path = entry.map_err(failed)?.path();
        if core::is_session_set_worktree(&root, &path) {
            names.extend(path.file_name().map(|name| name.to_string_lossy().into_owned()));
        }
    }
    names.sort();
    Ok(names)
}

/// Make the set folder `set` again when it is gone, with the project's
/// agent config in it. Returns the warnings, or `None` when it was there.
pub fn restore_session_set_folder(project: &Project, set: &Path, branch: &str) -> Result<Option<Vec<String>>, String> {
    core::ensure_project_writable(project)?;
    let root = project_root(project)?;
    if set != set_folder(&root, branch)? {
        return Err(format!("{} is not the session folder of branch {}", set.display(), branch));
    }
    if let Some(reason) = project_write_refusal(&root, set) {
        return Err(format!("Cannot restore the session folder: {}", reason));
    }
    refuse_linked_place(set)?;
    if fs::symlink_metadata(set).is_ok() && !super::holds_only_ds_store(set) {
        return session_set_of(&root, set).map(|_| None);
    }
    fs::create_dir_all(set).map_err(|e| format!("Cannot create {}: {}", set.display(), e))?;
    Ok(Some(write_config(project, &root, set, true)))
}

/// `folder` as a canonical path, if it is the folder of a session set of the
/// project folder `project_dir`: a real folder in the one place sets go.
pub fn session_set_of(project_dir: &Path, folder: &Path) -> Result<PathBuf, String> {
    let root = canonical(project_dir)?;
    let set = canonical(folder)?;
    if !core::is_session_set_folder(&root, &set) || !set.is_dir() {
        return Err(format!("{} is not a session folder of this project", folder.display()));
    }
    Ok(set)
}

/// What [`remove_session_set_folder`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetFolderRemoval {
    Removed,
    /// Kept: it holds these files, which are not Automatic's. At most
    /// [`MAX_NAMED_FILES`] are named, with the count of all.
    Kept { files: Vec<String>, count: usize },
}

/// Remove the set folder `set` of `project`, once its worktrees are gone.
/// Kept whole when it holds a file Automatic did not write, or one that
/// changed since. Files are deleted one by one and folders only when empty,
/// so a file written meanwhile survives. Already gone counts as removed.
pub fn remove_session_set_folder(project: &Project, set: &Path) -> Result<SetFolderRemoval, String> {
    core::ensure_project_writable(project)?;
    if fs::symlink_metadata(set).is_err_and(|e| e.kind() == ErrorKind::NotFound) {
        return Ok(SetFolderRemoval::Removed);
    }
    let set = session_set_of(&project_root(project)?, set)?;
    if super::holds_only_ds_store(&set) {
        // Finder can make it again after a removal.
        clear_ds_store_folder(&set)?;
        return Ok(SetFolderRemoval::Removed);
    }
    let known = read_record(&set)?.files;
    let ours = |rel: &str, path: &Path| -> Result<bool, String> {
        Ok(rel == SET_RECORD
            || path.file_name().is_some_and(|name| name == ".DS_Store")
            || (rel == core::LOCAL_SETTINGS_FILE && core::local_settings_are_automatics(project, &set))
            || known.get(rel).is_some_and(|held| content_of(path).is_ok_and(|now| now.as_ref() == Some(held))))
    };
    let mut files = Vec::new();
    files_at(&set, &mut files, 0)?;
    let mut kept = Vec::new();
    for path in &files {
        let rel = relative(&set, path)?;
        if !ours(&rel, path)? {
            kept.push(super::shown_path(&rel));
        }
    }
    if !kept.is_empty() {
        let count = kept.len();
        kept.sort();
        kept.truncate(MAX_NAMED_FILES);
        return Ok(SetFolderRemoval::Kept { files: kept, count });
    }
    // The record goes last, so a removal that stops part way can go on.
    files.sort_by_key(|path| path.ends_with(SET_RECORD));
    for path in &files {
        // Read again right before it goes: it may have changed meanwhile.
        let rel = relative(&set, path)?;
        if !ours(&rel, path)? {
            return Ok(SetFolderRemoval::Kept { files: vec![super::shown_path(&rel)], count: 1 });
        }
        fs::remove_file(path).map_err(|e| format!("Cannot delete {}: {}", path.display(), e))?;
    }
    remove_empty_folders(&set)?;
    Ok(SetFolderRemoval::Removed)
}

/// Copy `project`'s agent config into each of its sets again, after the
/// project's own sync. Returns one line for each set that was not synced.
pub(super) fn sync_project_sets(project: &Project) -> Vec<String> {
    let Ok(root) = fs::canonicalize(&project.directory) else { return Vec::new() };
    let Ok(entries) = fs::read_dir(root.join(core::SESSION_WORKTREE_DIR).join(core::SESSION_SETS)) else {
        // A project without sets, which is nearly every one.
        return Vec::new();
    };
    let mut failures = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        let Ok(set) = session_set_of(&root, &entry.path()) else { continue };
        // Only a set Automatic finished making. Links out of the project
        // resolve elsewhere, so `session_set_of` refused those.
        if fs::symlink_metadata(set.join(SET_RECORD)).is_ok() {
            for problem in write_config(project, &root, &set, false) {
                eprintln!("[automatic] session folder sync: {}: {}", set.display(), problem);
                failures.push(format!("{}: {}", set.display(), problem));
            }
        }
    }
    failures
}

/// Check out a worktree of each of `repositories` in the set of `branch`.
/// Returns them with their warnings. When one fails, removes the others.
fn check_out_all(
    project: &Project,
    repositories: &[String],
    branch: &str,
) -> Result<(Vec<CreatedSetRepository>, Vec<String>), String> {
    let mut seen = HashSet::new();
    if repositories.is_empty() {
        return Err("Choose at least one repository.".to_string());
    }
    if let Some(twice) = repositories.iter().find(|name| !seen.insert(name.as_str())) {
        return Err(format!("{} is named twice.", super::shown_path(twice)));
    }
    let (mut made, mut warnings) = (Vec::<CreatedSetRepository>::new(), Vec::new());
    for name in repositories {
        let place = SessionPlace { repository: Some(name.clone()), in_set: true };
        let added = check_out_at(project, &place, branch).and_then(|created| {
            let folder = canonical(Path::new(&created.folder))?.to_string_lossy().into_owned();
            Ok((folder, created))
        });
        match added {
            Ok((folder, created)) => {
                warnings.extend(created.warnings.into_iter().map(|warning| format!("{}: {}", name, warning)));
                made.push(CreatedSetRepository { name: name.clone(), folder, start_branch: created.start_branch });
            }
            Err(error) => {
                let error = format!("{}: {}", super::shown_path(name), error.trim_end_matches('.'));
                let left = undo_checkouts(project, &made, branch);
                return Err(std::iter::once(error).chain(left).collect::<Vec<_>>().join(". "));
            }
        }
    }
    Ok((made, warnings))
}

/// Remove the worktrees `made` on `branch`, which no session has used.
/// Returns what is left of them, as sentences for the user.
fn undo_checkouts(project: &Project, made: &[CreatedSetRepository], branch: &str) -> Vec<String> {
    made.iter()
        .filter_map(|repository| {
            let folder = Path::new(&repository.folder);
            remove_session_worktree(project, folder, branch, repository.start_branch.as_deref(), &|| false)
                .left_behind(folder, branch)
        })
        .collect()
}

/// Copy `project`'s agent config into the set `set` and record what is there.
/// `fresh`: nothing but Automatic has written in it yet. Returns what did not
/// work: the set is usable without its config.
fn write_config(project: &Project, root: &Path, set: &Path, fresh: bool) -> Vec<String> {
    let mut problems = Vec::new();
    // Read before the sync, which adds its sections to an edited file.
    let theirs = match if fresh { Ok(HashSet::new()) } else { files_not_ours(set) } {
        Ok(theirs) => theirs,
        Err(e) => return vec![e],
    };
    let written = match copy_config(project, root, set, fresh, &mut problems) {
        Ok(written) => written,
        Err(e) => {
            problems.push(format!("The project's agent config was not copied into the session folder: {}", e));
            Vec::new()
        }
    };
    if let Err(e) = record_files(set, &written, &theirs, fresh) {
        problems.push(format!("Automatic could not record the files it wrote, so it may keep this folder when the session is archived: {}", e));
    }
    problems
}

/// Copy the project folder's instruction files into a `fresh` set, then sync
/// `project` into it. Returns the paths written.
fn copy_config(project: &Project, root: &Path, set: &Path, fresh: bool, problems: &mut Vec<String>) -> Result<Vec<PathBuf>, String> {
    core::ensure_project_syncable(project)?;
    let mut copy = project.clone();
    copy.directory = set.to_str().ok_or_else(|| format!("{} is not a UTF-8 path", set.display()))?.to_string();
    // The set is in no repository, so nothing there needs hiding from git.
    copy.manage_gitignore = false;
    if copy.agents.is_empty() {
        return Ok(Vec::new());
    }
    let mut written = Vec::new();
    if fresh {
        // The user's own text is only in the project folder's files, and
        // sync adds Automatic's sections to whatever is there.
        for target in instruction_targets(project) {
            match copy_text(root, set, &target.filename) {
                Ok(copied) => written.extend(copied),
                Err(e) => problems.push(format!("{} was not copied: {}", target.filename, e)),
            }
        }
    }
    let synced = sync_to_directory(&mut copy)?;
    written.extend(synced.into_iter().map(|path| if Path::new(&path).is_absolute() { path.into() } else { set.join(path) }));
    Ok(written)
}

/// Copy the text file `rel` from `root` into `set`. `None` when there is none.
fn copy_text(root: &Path, set: &Path, rel: &str) -> Result<Option<PathBuf>, String> {
    let Some(text) = read_project_text(root, &root.join(rel))? else { return Ok(None) };
    let path = set.join(rel);
    write_project_file(set, &path, &text)?;
    Ok(Some(path))
}

/// Record what the files Automatic wrote in `set` hold now: every file
/// outside a repository's worktree when the set is `fresh`, else `written`
/// and the files recorded before that did not change. `theirs` held
/// something of the user's or an agent's before the sync, so none of them
/// is recorded.
fn record_files(set: &Path, written: &[PathBuf], theirs: &HashSet<PathBuf>, fresh: bool) -> Result<(), String> {
    let mut paths = Vec::new();
    let mut record = SetRecord::default();
    if fresh {
        paths = files_beside_repositories(set)?;
    } else {
        for (rel, held) in read_record(set)?.files {
            if content_of(&set.join(&rel))?.as_ref() == Some(&held) {
                record.files.insert(rel, held);
            }
        }
        for path in written {
            files_at(path, &mut paths, 0)?;
        }
    }
    for path in paths.into_iter().filter(|path| !theirs.contains(path)) {
        if let Some(held) = content_of(&path)? {
            record.files.insert(relative(set, &path)?, held);
        }
    }
    record.files.remove(SET_RECORD);
    let text = serde_json::to_string_pretty(&record).map_err(|e| format!("Cannot encode {}: {}", SET_RECORD, e))?;
    write_project_file(set, &set.join(SET_RECORD), &text)
}

/// Every file and link in `set` that is not in a repository's worktree.
fn files_beside_repositories(set: &Path) -> Result<Vec<PathBuf>, String> {
    let failed = |e| format!("Cannot list {}: {}", set.display(), e);
    let mut files = Vec::new();
    for entry in fs::read_dir(set).map_err(failed)? {
        let path = entry.map_err(failed)?.path();
        if fs::symlink_metadata(path.join(".git")).is_err() {
            files_at(&path, &mut files, 0)?;
        }
    }
    Ok(files)
}

/// The files of [`files_beside_repositories`] that do not hold what the
/// record says Automatic left there.
fn files_not_ours(set: &Path) -> Result<HashSet<PathBuf>, String> {
    let known = read_record(set)?.files;
    let mut theirs = HashSet::new();
    for path in files_beside_repositories(set)? {
        let ours = match relative(set, &path) {
            Ok(rel) => known.get(&rel).is_some_and(|held| content_of(&path).is_ok_and(|now| now.as_ref() == Some(held))),
            Err(_) => false,
        };
        if !ours {
            theirs.insert(path);
        }
    }
    Ok(theirs)
}

/// The record of `set`. A set without one has none of Automatic's files.
fn read_record(set: &Path) -> Result<SetRecord, String> {
    let path = set.join(SET_RECORD);
    match read_project_text(set, &path)? {
        Some(text) => {
            let mut record: SetRecord = serde_json::from_str(&text).map_err(|e| format!("{} is damaged: {}", path.display(), e))?;
            // An agent can write here, and only files in the set are read.
            record.files.retain(|rel, _| Path::new(rel).components().all(|part| matches!(part, Component::Normal(_))));
            Ok(record)
        }
        None => Ok(SetRecord::default()),
    }
}

/// What the file or link at `path` holds: the SHA-256 of a file, or where a
/// link points. `None` when nothing is there, or anything else is.
fn content_of(path: &Path) -> Result<Option<String>, String> {
    let failed = |e| format!("Cannot read {}: {}", path.display(), e);
    let kind = match fs::symlink_metadata(path) {
        Ok(meta) => meta.file_type(),
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => return Ok(None),
        Err(e) => return Err(failed(e)),
    };
    if kind.is_symlink() {
        return fs::read_link(path).map(|to| Some(format!("link:{}", to.display()))).map_err(failed);
    }
    if !kind.is_file() {
        return Ok(None);
    }
    fs::read(path).map(|bytes| Some(hex::encode(Sha256::digest(&bytes)))).map_err(failed)
}

/// `path`, which is in `set`, relative to it with `/` separators.
fn relative(set: &Path, path: &Path) -> Result<String, String> {
    core::git_activity::relative_slash_path(set, path).ok_or_else(|| format!("{} has a name Automatic cannot record", path.display()))
}

/// Remove `folder` and the folders in it, all of which must be empty.
fn remove_empty_folders(folder: &Path) -> Result<(), String> {
    let failed = |e| format!("Cannot remove {}: {}", folder.display(), e);
    for entry in fs::read_dir(folder).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        // A file here was written since the check, and stops the removal.
        if entry.file_type().map_err(failed)?.is_dir() {
            remove_empty_folders(&entry.path())?;
        }
    }
    fs::remove_dir(folder).map_err(failed)
}

/// Refuse `set` when a folder above it is a link, so a set is never made
/// anywhere but its own place.
fn refuse_linked_place(set: &Path) -> Result<(), String> {
    let parent = set.ancestors().skip(1).find(|folder| fs::symlink_metadata(folder).is_ok());
    match parent {
        Some(parent) if canonical(parent)? != parent => {
            Err(format!("Cannot make the session folder: {} is a link to another folder", parent.display()))
        }
        _ => Ok(()),
    }
}

/// Remove `folder` if it is there and empty. Anything else is left as it is:
/// the caller already reports why the set was not made.
fn remove_if_empty(folder: &Path) {
    let _ = fs::remove_dir(folder);
}

/// The set folder for `branch` in the canonical project folder `root`.
fn set_folder(root: &Path, branch: &str) -> Result<PathBuf, String> {
    Ok(root.join(core::SESSION_WORKTREE_DIR).join(core::SESSION_SETS).join(worktree_folder_name(branch)?))
}

fn project_root(project: &Project) -> Result<PathBuf, String> {
    canonical(Path::new(&project.directory))
}

fn canonical(path: &Path) -> Result<PathBuf, String> {
    fs::canonicalize(path).map_err(|e| format!("Could not find the folder {}: {}", path.display(), e))
}

#[cfg(test)]
#[path = "session_sets_tests.rs"]
pub(crate) mod tests;
