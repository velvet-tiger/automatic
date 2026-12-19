//! Commands for the Git area: thin wrappers over `core::git_ops`.
//!
//! Each resolves the project from the registry, never from a folder the
//! caller names, so a command cannot be pointed at an arbitrary path. Every
//! command only reads, so each works for read-only and archived projects
//! too. Git runs on a blocking worker. Each command returns `None` when git
//! is not installed or the project folder is not in a git repository.

use crate::core::git_ops::branches::Branches;
use crate::core::git_ops::diff::{DiffSource, GitFileDiff};
use crate::core::git_ops::log::{CommitDetail, LogPage, LogScope};
use crate::core::git_ops::remotes::RemoteInfo;
use crate::core::git_ops::stash::StashEntry;
use crate::core::git_ops::status::GitStatus;
use crate::core::git_ops::tags::TagInfo;
use crate::core::git_ops::GitRepo;

/// Open the repository of the registered project `project`.
fn open_project_repo(project: &str) -> Result<Option<GitRepo>, String> {
    let ident = crate::core::canonical_project_ident(project)?;
    let raw = crate::core::read_project(&ident)?;
    let project: crate::core::Project =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid project data: {}", e))?;
    let dir = crate::core::git_activity::project_git_dir(&project)?;
    GitRepo::open(&dir)
}

/// Run `read` on the project's repository on a blocking worker.
async fn read_repo<T, F>(project: String, read: F) -> Result<Option<T>, String>
where
    T: Send + 'static,
    F: FnOnce(&GitRepo) -> Result<T, String> + Send + 'static,
{
    tokio::task::spawn_blocking(move || match open_project_repo(&project)? {
        Some(repo) => read(&repo).map(Some),
        None => Ok(None),
    })
    .await
    .map_err(|e| format!("Git read task failed: {}", e))?
}

/// The working tree's state: changed files, branch, upstream, any operation
/// in progress and the last fetch.
#[tauri::command]
pub async fn git_status(project: String) -> Result<Option<GitStatus>, String> {
    read_repo(project, |repo| repo.status()).await
}

/// Every local and remote branch.
#[tauri::command]
pub async fn git_branches(project: String) -> Result<Option<Branches>, String> {
    read_repo(project, |repo| repo.branches()).await
}

/// Every remote with its addresses.
#[tauri::command]
pub async fn git_remotes(project: String) -> Result<Option<Vec<RemoteInfo>>, String> {
    read_repo(project, |repo| repo.remotes()).await
}

/// One page of history. `scope` is `all`, `current` or `branch`, with
/// `branch` a full branch ref for the last. `find` narrows to matching
/// commits.
#[tauri::command]
pub async fn git_log(
    project: String,
    scope: String,
    branch: Option<String>,
    find: Option<String>,
    skip: usize,
    limit: usize,
) -> Result<Option<LogPage>, String> {
    let scope = LogScope::parse(&scope, branch.as_deref())?;
    read_repo(project, move |repo| {
        repo.log(&scope, find.as_deref(), skip, limit)
    })
    .await
}

/// One commit's full detail and changed files.
#[tauri::command]
pub async fn git_commit_detail(
    project: String,
    hash: String,
) -> Result<Option<CommitDetail>, String> {
    read_repo(project, move |repo| repo.commit_detail(&hash)).await
}

/// The diff of one file. `source` is `unstaged`, `staged`, `untracked` or
/// `commit`, with `hash` for the last.
#[tauri::command]
pub async fn git_file_diff(
    project: String,
    path: String,
    source: String,
    hash: Option<String>,
) -> Result<Option<GitFileDiff>, String> {
    let source = DiffSource::parse(&source, hash.as_deref())?;
    read_repo(project, move |repo| repo.file_diff(&path, &source)).await
}

/// Every stash, named by its commit hash.
#[tauri::command]
pub async fn git_stashes(project: String) -> Result<Option<Vec<StashEntry>>, String> {
    read_repo(project, |repo| repo.stashes()).await
}

/// Every tag.
#[tauri::command]
pub async fn git_tags(project: String) -> Result<Option<Vec<TagInfo>>, String> {
    read_repo(project, |repo| repo.tags()).await
}
