//! Commands for the Git area: thin wrappers over `core::git_ops`.
//!
//! Each resolves the project from the registry, never from a folder the
//! caller names, so a command cannot be pointed at an arbitrary path. Git
//! runs on a blocking worker. Each read returns `None` when git is not
//! installed or the project folder is not in a git repository.
//!
//! A project folder that only holds repositories has none of its own. Its
//! commands take `repository`, a name [`git_repositories`] listed. It is
//! matched against the folder's repositories, so it cannot name a path.
//!
//! Reads work in any folder. Writes are git actions the user starts, so,
//! like their terminal, they also run in read-only and archived projects.
//! Each write checks, right before it runs, that the folder is trusted for
//! git actions with the repository's current fingerprint
//! ([`GitRepo::for_writes`]). One write runs per project at a time,
//! network actions included, and [`git_cancel`] stops it. No lock is held
//! while git runs.
//!
//! Fetch, pull and push report git's progress to the window as
//! [`GIT_PROGRESS_EVENT`] events. A remote change made here keeps the
//! folder's git trust when it changed nothing else ([`keep_trust`]).

use crate::core::git_ops::branches::{Branches, MergeHints};
use crate::core::git_ops::diff::{DiffSource, GitFileDiff};
use crate::core::git_ops::log::{CommitDetail, LogPage, LogScope};
use crate::core::git_ops::remotes::RemoteInfo;
use crate::core::git_ops::stash::StashEntry;
use crate::core::git_ops::status::GitStatus;
use crate::core::git_ops::tags::TagInfo;
use crate::core::git_ops::fingerprint::GitTrustScan;
use crate::core::git_ops::write::branches::{DeleteOutcome, StartPoint, SwitchChanges};
use crate::core::git_ops::write::changes::{AmendInfo, CommitResult};
use crate::core::git_ops::operation::OperationState;
use crate::core::git_ops::write::clean::CleanPreview;
use crate::core::git_ops::write::conflicts::{parse_operation, MarkOutcome, Side};
use crate::core::git_ops::write::ignore::GitignoreView;
use crate::core::git_ops::write::integrate::{IntegrateAction, IntegrateOutcome, IntegratePreview, PickAction};
use crate::core::git_ops::write::network::{FetchTarget, PullMode, PullOutcome, PushOutcome, PushPolicy, PushRequest};
use crate::core::git_ops::write::undo::{UndoLog, UndoPreview};
use crate::core::git_ops::write::progress::{ProgressSink, ProgressUpdate};
use crate::core::git_ops::write::remotes::RemoteChange;
use crate::core::git_ops::write::{CancelFlag, WriteRepo};
use crate::core::git_ops::GitRepo;
use crate::agent_sessions::events::SessionGitAction;
use crate::agent_sessions::session_git::{self, GitCheckout};
use crate::agent_sessions::task_move_log::MoveTask;
use crate::agent_sessions::set_merge::{self, RepositoryMerge, RepositoryWork};
use crate::agent_sessions::transcript::TranscriptStore;
use crate::agent_sessions::trust::{FolderTrust, TrustStore};

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// The checkout a command acts on. Without `session`, the registered
/// project `project`'s folder, or the repository named `repository` inside
/// it ([`crate::core::project_repository`]). With it, the folder that session's direct
/// git actions use ([`GitCheckout::for_session`]): read from its saved
/// record, which must belong to `project`. For a session that works on
/// several repositories, `repository` then names one of those.
fn checkout_for(project: &str, session: Option<&str>, repository: Option<&str>) -> Result<GitCheckout, String> {
    Ok(project_checkout(project, session, repository)?.checkout)
}

/// What [`project_checkout`] read.
pub(super) struct ProjectCheckout {
    pub(super) checkout: GitCheckout,
    pub(super) project: crate::core::Project,
    /// The session's saved record, when a session was named.
    pub(super) record: Option<crate::agent_sessions::transcript::SessionRecord>,
}

impl ProjectCheckout {
    /// The merge branch hints of the project and the session's record.
    pub(super) fn merge_hints(&self) -> MergeHints<'_> {
        match &self.record {
            Some(record) => record.merge_hints(&self.project),
            None => MergeHints::setting(self.project.merge_branch.as_deref()),
        }
    }
}

/// [`checkout_for`], with the project and record it read.
pub(super) fn project_checkout(project: &str, session: Option<&str>, repository: Option<&str>) -> Result<ProjectCheckout, String> {
    let ident = crate::core::canonical_project_ident(project)?;
    let raw = crate::core::read_project(&ident)?;
    let found: crate::core::Project =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid project data: {}", e))?;
    let dir = crate::core::git_activity::project_git_dir(&found)?;
    let Some(id) = session else {
        let dir = crate::core::project_repository(&dir, repository)?;
        return Ok(ProjectCheckout { checkout: GitCheckout::Own(dir), project: found, record: None });
    };
    let record = TranscriptStore::default_location()?.load_record(id)?.checkout_view(repository)?;
    let record_ident = crate::core::canonical_project_ident(&record.project)?;
    let dir = match (repository, &record.worktree_branch) {
        // A session in the project folder works in the repository itself.
        (Some(_), None) => crate::core::project_repository(&dir, repository)?,
        _ => dir,
    };
    let checkout = session_git::session_checkout(&ident, &dir, &record, &record_ident)?;
    Ok(ProjectCheckout { checkout, project: found, record: Some(record) })
}

/// A session that runs in a session set, with what merging it needs.
pub(super) struct SessionSetRecord {
    pub(super) record: crate::agent_sessions::transcript::SessionRecord,
    pub(super) project: crate::core::Project,
    /// The project's folder.
    pub(super) dir: std::path::PathBuf,
}

/// Session `session` of `project` when it runs in a session set, or `None`
/// for any other session. Refused when it belongs to another project.
pub(super) fn session_set(project: &str, session: &str) -> Result<Option<SessionSetRecord>, String> {
    let record = TranscriptStore::default_location()?.load_record(session)?;
    if !record.runs_in_set() {
        return Ok(None);
    }
    let ident = crate::agent_sessions::rail::check_session_project(&record, project)?;
    let project = crate::agent_sessions::rail::read_project(&ident)?;
    let dir = crate::core::git_activity::project_git_dir(&project)?;
    Ok(Some(SessionSetRecord { record, project, dir }))
}

/// Run `read` on the project's repository, with the project, on a
/// blocking worker.
async fn read_with_project<T, F>(project: String, repository: Option<String>, read: F) -> Result<Option<T>, String>
where
    T: Send + 'static,
    F: FnOnce(&GitRepo, &crate::core::Project) -> Result<T, String> + Send + 'static,
{
    tokio::task::spawn_blocking(move || {
        let found = project_checkout(&project, None, repository.as_deref())?;
        match GitRepo::open(found.checkout.dir())? {
            Some(repo) => read(&repo, &found.project).map(Some),
            None => Ok(None),
        }
    })
    .await
    .map_err(|e| format!("Git read task failed: {}", e))?
}

/// Run `read` on the repository of [`checkout_for`]'s checkout on a
/// blocking worker.
async fn read_at<T, F>(project: String, session: Option<String>, repository: Option<String>, read: F) -> Result<Option<T>, String>
where
    T: Send + 'static,
    F: FnOnce(&GitRepo, &GitCheckout) -> Result<T, String> + Send + 'static,
{
    tokio::task::spawn_blocking(move || {
        let checkout = checkout_for(&project, session.as_deref(), repository.as_deref())?;
        match GitRepo::open(checkout.dir())? {
            Some(repo) => read(&repo, &checkout).map(Some),
            None => Ok(None),
        }
    })
    .await
    .map_err(|e| format!("Git read task failed: {}", e))?
}

/// Run `read` on the project's repository on a blocking worker.
async fn read_repo<T, F>(project: String, repository: Option<String>, read: F) -> Result<Option<T>, String>
where
    T: Send + 'static,
    F: FnOnce(&GitRepo) -> Result<T, String> + Send + 'static,
{
    read_at(project, None, repository, move |repo, _| read(repo)).await
}

/// The repositories of `project` the Git area and Summary can show.
#[tauri::command]
pub async fn git_repositories(project: String) -> Result<ProjectRepositories, String> {
    tokio::task::spawn_blocking(move || {
        let found = project_checkout(&project, None, None)?;
        // Asks git, not the folder: a project inside a larger repository
        // has no `.git` of its own, and its commands read that repository.
        if GitRepo::open(found.checkout.dir())?.is_some() {
            return Ok(ProjectRepositories { project_is_repository: true, repositories: Vec::new() });
        }
        let repositories = crate::core::nested_repository_names(found.checkout.dir());
        Ok(ProjectRepositories { project_is_repository: false, repositories })
    })
    .await
    .map_err(|e| format!("Git read task failed: {}", e))?
}

/// Which repositories a project's git commands can act on.
#[derive(Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRepositories {
    /// The project folder is in a repository, so the commands need no name.
    pub project_is_repository: bool,
    /// When it is not: the names to pass as `repository`.
    pub repositories: Vec<String>,
}

/// The working tree's state: changed files, branch, upstream, any operation
/// in progress and the last fetch. With `session`, the session's checkout.
#[tauri::command]
pub async fn git_status(project: String, session: Option<String>, repository: Option<String>) -> Result<Option<GitStatus>, String> {
    read_at(project, session, repository, |repo, _| repo.status()).await
}

/// Every local and remote branch. The main branch follows the project's
/// "Merge into" setting.
#[tauri::command]
pub async fn git_branches(project: String, repository: Option<String>) -> Result<Option<Branches>, String> {
    read_with_project(project, repository, |repo, found| {
        let mut branches = repo.branches()?;
        branches.apply_merge_setting(found.merge_branch.as_deref());
        Ok(branches)
    })
    .await
}

/// Every remote with its addresses. With `session`, as the session's
/// checkout sees them.
#[tauri::command]
pub async fn git_remotes(project: String, session: Option<String>, repository: Option<String>) -> Result<Option<Vec<RemoteInfo>>, String> {
    read_at(project, session, repository, |repo, _| repo.remotes()).await
}

/// One page of history. `scope` is `all`, `current`, `branch` or `tag`,
/// with `branch` a full branch or tag ref for the last two. `find` narrows
/// to matching commits.
#[tauri::command]
pub async fn git_log(
    project: String,
    repository: Option<String>,
    scope: String,
    branch: Option<String>,
    find: Option<String>,
    skip: usize,
    limit: usize,
) -> Result<Option<LogPage>, String> {
    let scope = LogScope::parse(&scope, branch.as_deref())?;
    read_with_project(project, repository, move |repo, found| {
        repo.log(&scope, find.as_deref(), skip, limit, found.merge_branch.as_deref())
    })
    .await
}

/// One commit's full detail and changed files.
#[tauri::command]
pub async fn git_commit_detail(
    project: String,
    repository: Option<String>,
    hash: String,
) -> Result<Option<CommitDetail>, String> {
    read_repo(project, repository, move |repo| repo.commit_detail(&hash)).await
}

/// The diff of one file. `source` is `unstaged`, `staged`, `untracked` or
/// `commit`, with `hash` for the last.
#[tauri::command]
pub async fn git_file_diff(
    project: String,
    repository: Option<String>,
    path: String,
    source: String,
    hash: Option<String>,
) -> Result<Option<GitFileDiff>, String> {
    let source = DiffSource::parse(&source, hash.as_deref())?;
    read_repo(project, repository, move |repo| repo.file_diff(&path, &source)).await
}

/// Every stash, named by its commit hash.
#[tauri::command]
pub async fn git_stashes(project: String, repository: Option<String>) -> Result<Option<Vec<StashEntry>>, String> {
    read_repo(project, repository, |repo| repo.stashes()).await
}

/// Every tag.
#[tauri::command]
pub async fn git_tags(project: String, repository: Option<String>) -> Result<Option<Vec<TagInfo>>, String> {
    read_repo(project, repository, |repo| repo.tags()).await
}

/// The trust of `project`'s folder for git actions.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitTrustState {
    /// Git actions may run: the folder is trusted and its git settings and
    /// hooks match what the user trusted.
    pub trusted: bool,
    /// The folder was trusted for git actions, but its git settings or
    /// hooks changed since.
    pub changed: bool,
    /// The folder was trusted for git actions, but Automatic's check
    /// changed since it was, in a way that cannot be compared, so it needs
    /// trust again.
    /// When set, `changed` is false: the repository may not have changed.
    pub check_changed: bool,
    /// The folder's agent trust. One review covers both: trusting for git
    /// actions trusts the folder for agent sessions too when it is not
    /// already, as trusting it for sessions covers git.
    pub folder: FolderTrust,
    /// What git actions would run.
    pub git: GitTrustScan,
}

/// Whether git actions may run in `project`'s folder, or with `session` in
/// the session's checkout, and what they would run there.
#[tauri::command]
pub async fn git_trust(project: String, session: Option<String>, repository: Option<String>) -> Result<Option<GitTrustState>, String> {
    let store = TrustStore::default_location()?;
    read_at(project, session, repository, move |repo, checkout| {
        checkout.carry_over_trust(&store)?;
        let git = repo.trust_scan()?;
        let folder = store.folder_trust(repo.dir())?;
        let trusted = checkout.git_trusted(&store, &git)?;
        let check_changed = !trusted && checkout.check_changed(&store)?;
        let changed = !trusted && !check_changed && checkout.trust_recorded(&store)?;
        Ok(GitTrustState {
            trusted,
            changed,
            check_changed,
            folder,
            git,
        })
    })
    .await
}

/// Trust `project`'s folder, or with `session` the session's checkout,
/// for git actions. `git_fingerprint` is the one [`git_trust`] returned;
/// `settings_fingerprint` is its folder's, needed when the folder is not
/// yet trusted for agent sessions. Fails when either changed since.
#[tauri::command]
pub async fn git_trust_folder(
    project: String,
    session: Option<String>,
    repository: Option<String>,
    settings_fingerprint: Option<String>,
    git_fingerprint: String,
) -> Result<(), String> {
    let store = TrustStore::default_location()?;
    let done = read_at(project, session, repository, move |repo, _| {
        let watched = store.watch(repo.dir())?;
        // Read before the store's lock is taken: no git runs under it.
        let now = repo.trust_scan()?;
        if let Some(reason) = now.untrustable {
            return Err(reason);
        }
        if now.fingerprint != git_fingerprint {
            return Err(
                "The repository's git settings or hooks changed while you were reviewing them. Review them again."
                    .to_string(),
            );
        }
        store.trust_git_watched(&watched, settings_fingerprint.as_deref(), &now.fingerprint)
    })
    .await?;
    done.ok_or_else(|| "This project's folder is not in a git repository.".to_string())
}

/// The writes running now, by project, each with the flag that stops it.
/// Taken only to add, find or remove an entry, never while git runs.
struct RunningWrites(Mutex<BTreeMap<String, CancelFlag>>);

/// The refusal of a write while another runs for the same project.
const ALREADY_RUNNING: &str = "Another git action is running in this project. Wait for it to finish.";

static RUNNING: RunningWrites = RunningWrites(Mutex::new(BTreeMap::new()));

impl RunningWrites {
    fn map(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, CancelFlag>> {
        // A panic while holding it left the map whole: each change is one call.
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Record a write for `key`, or refuse when one already runs there.
    fn start(&'static self, key: String) -> Result<(RunningEntry, CancelFlag), String> {
        self.try_start(key).ok_or_else(|| ALREADY_RUNNING.to_string())
    }

    /// Record a write for `key`. `None` when one already runs there.
    fn try_start(&'static self, key: String) -> Option<(RunningEntry, CancelFlag)> {
        let mut map = self.map();
        if map.contains_key(&key) {
            return None;
        }
        let cancel = CancelFlag::default();
        map.insert(key.clone(), cancel.clone());
        Some((RunningEntry { writes: self, key }, cancel))
    }

    fn cancel(&self, key: &str) {
        if let Some(flag) = self.map().get(key) {
            flag.cancel();
        }
    }
}

/// Removes a project's entry from its [`RunningWrites`] when its write ends.
struct RunningEntry {
    writes: &'static RunningWrites,
    key: String,
}

impl Drop for RunningEntry {
    fn drop(&mut self) {
        self.writes.map().remove(&self.key);
    }
}

/// Run `job` on a blocking worker as `project`'s one running write. Refused
/// while another write runs for the same project, whichever checkout it
/// is in: every checkout of a project shares its refs.
async fn run_write<T, F>(project: &str, job: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(CancelFlag) -> Result<T, String> + Send + 'static,
{
    let started = RUNNING.start(crate::core::canonical_project_ident(project)?)?;
    run_started(started, job).await
}

/// [`run_write`], for a caller that waits its turn: `None`, with `job` not
/// run, while another write runs for the same project.
pub(super) async fn run_write_unless_busy<T, F>(project: &str, job: F) -> Result<Option<T>, String>
where
    T: Send + 'static,
    F: FnOnce(CancelFlag) -> Result<T, String> + Send + 'static,
{
    match RUNNING.try_start(crate::core::canonical_project_ident(project)?) {
        Some(started) => run_started(started, job).await.map(Some),
        None => Ok(None),
    }
}

/// Run `job` on a blocking worker as the write [`RunningWrites`] recorded.
async fn run_started<T, F>((entry, cancel): (RunningEntry, CancelFlag), job: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(CancelFlag) -> Result<T, String> + Send + 'static,
{
    let result = tokio::task::spawn_blocking(move || job(cancel))
        .await
        .map_err(|e| format!("Git action failed: {}", e))?;
    drop(entry);
    result
}

/// `writer` with the undo log of its checkout.
pub(super) fn with_undo(writer: WriteRepo<'_>) -> Result<WriteRepo<'_>, String> {
    let log = undo_log(writer.top())?;
    Ok(writer.with_undo_log(log))
}

/// Run `write` on the repository of [`checkout_for`]'s checkout, after the
/// trust check ([`GitCheckout::git_trusted`]).
async fn write_at<T, F>(project: String, session: Option<String>, repository: Option<String>, write: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&WriteRepo<'_>) -> Result<T, String> + Send + 'static,
{
    let store = TrustStore::default_location()?;
    let key = project.clone();
    run_write(&key, move |cancel| {
        let checkout = checkout_for(&project, session.as_deref(), repository.as_deref())?;
        let Some(repo) = GitRepo::open(checkout.dir())? else {
            return Err("This folder is not in a git repository, or git is not installed.".to_string());
        };
        checkout.carry_over_trust(&store)?;
        let writer = repo.for_writes_scanned(|scan| checkout.git_trusted(&store, scan), cancel)?;
        write(&with_undo(writer)?)
    })
    .await
}

/// Run `write` on `project`'s repository, on a blocking worker, after the
/// trust check. Refused while another write runs for the same project.
async fn write_repo<T, F>(project: String, repository: Option<String>, write: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&WriteRepo<'_>) -> Result<T, String> + Send + 'static,
{
    write_at(project, None, repository, write).await
}

/// Stop the git action running in `project`, if one is. Its command then
/// fails with "You stopped ...".
#[tauri::command]
pub fn git_cancel(project: String) -> Result<(), String> {
    let key = crate::core::canonical_project_ident(&project)?;
    RUNNING.cancel(&key);
    Ok(())
}

/// Stage `paths`, or every change when `paths` is `None`. With `session`,
/// in the session's checkout.
#[tauri::command]
pub async fn git_stage(project: String, session: Option<String>, repository: Option<String>, paths: Option<Vec<String>>) -> Result<(), String> {
    write_at(project, session, repository, move |w| w.stage(paths.as_deref())).await
}

/// Unstage `paths`, or everything when `paths` is `None`. With `session`,
/// in the session's checkout.
#[tauri::command]
pub async fn git_unstage(project: String, session: Option<String>, repository: Option<String>, paths: Option<Vec<String>>) -> Result<(), String> {
    write_at(project, session, repository, move |w| w.unstage(paths.as_deref())).await
}

/// Throw away the unstaged changes to `path`. An untracked file is deleted.
#[tauri::command]
pub async fn git_discard(project: String, repository: Option<String>, path: String, untracked: bool) -> Result<(), String> {
    write_repo(project, repository, move |w| w.discard(&path, untracked)).await
}

/// Commit the staged changes, or change the last commit when `amend`.
/// With `session`, in the session's checkout, and the session's chat
/// records the commit.
#[tauri::command]
pub async fn git_commit(app: tauri::AppHandle, project: String, session: Option<String>, repository: Option<String>, message: String, amend: bool) -> Result<CommitResult, String> {
    let Some(session) = session else {
        return write_repo(project, repository, move |w| w.commit(&message, amend)).await;
    };
    let named = repository.clone();
    let made = write_at(project, Some(session.clone()), repository, move |w| {
        let result = w.commit(&message, amend)?;
        // The commit is made, so a branch that cannot be read only leaves
        // it out of the chat's record.
        let branch = w.repo().head_branch().unwrap_or_else(|e| {
            eprintln!("[automatic] could not read the branch after a session commit: {}", e);
            None
        });
        Ok((result, branch))
    })
    .await;
    match made {
        Ok((result, branch)) => {
            let event = session_git::committed_event(branch, &result.hash, amend).in_repository(named.as_deref());
            super::agent_sessions::record_in_session(&app, &session, event).await;
            Ok(result)
        }
        Err(e) => {
            let action = if amend { SessionGitAction::Amend } else { SessionGitAction::Commit };
            super::agent_sessions::record_in_session(&app, &session, session_git::failed_event(action, &e).in_repository(named.as_deref())).await;
            Err(e)
        }
    }
}

/// What "Change the last commit" would change. `None` inside when there is
/// no commit yet. With `session`, in the session's checkout.
#[tauri::command]
pub async fn git_amend_info(project: String, session: Option<String>, repository: Option<String>) -> Result<Option<Option<AmendInfo>>, String> {
    read_at(project, session, repository, |repo, _| repo.amend_info()).await
}

/// A commit message for the staged changes, written by the active agent.
/// With `session`, the staged changes of the session's checkout.
#[tauri::command]
pub async fn git_ai_commit_message(project: String, session: Option<String>, repository: Option<String>) -> Result<String, String> {
    let staged = read_at(project, session, repository, |repo, _| repo.staged_summary())
        .await?
        .ok_or_else(|| "This project's folder is not in a git repository.".to_string())?;
    crate::core::ai_generate::generate_commit_message(&staged).await
}

/// One commit message for the staged changes of several repositories of
/// `project`, or with `session` of that session's checkouts of them.
#[tauri::command]
pub async fn git_ai_commit_message_across(
    project: String,
    session: Option<String>,
    repositories: Vec<String>,
) -> Result<String, String> {
    let mut staged = Vec::with_capacity(repositories.len());
    for name in repositories {
        let summary = read_at(project.clone(), session.clone(), Some(name.clone()), |repo, _| repo.staged_summary())
            .await?
            .ok_or_else(|| format!("{} is not a git repository, or git is not installed.", name))?;
        staged.push((name, summary));
    }
    if staged.is_empty() {
        return Err("Choose a repository first.".to_string());
    }
    crate::core::ai_generate::generate_commit_message_across(&staged).await
}

/// Make branch `name` at `start` (a hash or full ref; `None` for the
/// current commit), and switch to it when `switch`. `changes` (`bring` or
/// `stash`) says what happens to uncommitted changes when switching.
#[tauri::command]
pub async fn git_create_branch(
    project: String,
    repository: Option<String>,
    name: String,
    start: Option<String>,
    switch: bool,
    changes: Option<String>,
) -> Result<(), String> {
    let start = StartPoint::parse(start.as_deref())?;
    let switch = match switch {
        true => Some(SwitchChanges::parse(changes.as_deref().unwrap_or("bring"))?),
        false => None,
    };
    write_repo(project, repository, move |w| w.create_branch(&name, &start, switch)).await
}

/// Switch to the local branch `name`. `changes` is `bring` or `stash`.
#[tauri::command]
pub async fn git_switch_branch(project: String, repository: Option<String>, name: String, changes: String) -> Result<(), String> {
    let changes = SwitchChanges::parse(&changes)?;
    write_repo(project, repository, move |w| w.switch_branch(&name, changes)).await
}

/// Check out the remote branch `remote_ref` as the new local branch `local`
/// that tracks it. `changes` is `bring` or `stash`.
#[tauri::command]
pub async fn git_checkout_remote(project: String, repository: Option<String>, remote_ref: String, local: String, changes: Option<String>) -> Result<(), String> {
    let changes = SwitchChanges::parse(changes.as_deref().unwrap_or("bring"))?;
    write_repo(project, repository, move |w| w.checkout_remote(&remote_ref, &local, changes)).await
}

/// Rename the local branch `from` to `to`.
#[tauri::command]
pub async fn git_rename_branch(project: String, repository: Option<String>, from: String, to: String) -> Result<(), String> {
    write_repo(project, repository, move |w| w.rename_branch(&from, &to)).await
}

/// Delete the local branch `name`. Without `force`, a branch that is not
/// merged is kept and the reply says `notMerged`.
#[tauri::command]
pub async fn git_delete_branch(project: String, repository: Option<String>, name: String, force: bool) -> Result<DeleteOutcome, String> {
    write_repo(project, repository, move |w| w.delete_branch(&name, force)).await
}

/// Stash the working tree's changes. Returns the stash's hash.
#[tauri::command]
pub async fn git_stash_push(project: String, repository: Option<String>, message: Option<String>, include_untracked: bool) -> Result<String, String> {
    write_repo(project, repository, move |w| w.stash_push(message.as_deref(), include_untracked)).await
}

#[tauri::command]
pub async fn git_stash_apply(project: String, repository: Option<String>, hash: String) -> Result<(), String> {
    write_repo(project, repository, move |w| w.stash_apply(&hash)).await
}

/// Apply the stash, then drop it.
#[tauri::command]
pub async fn git_stash_pop(project: String, repository: Option<String>, hash: String) -> Result<(), String> {
    write_repo(project, repository, move |w| w.stash_pop(&hash)).await
}

/// Drop the stash with commit `hash`.
#[tauri::command]
pub async fn git_stash_drop(project: String, repository: Option<String>, hash: String) -> Result<(), String> {
    write_repo(project, repository, move |w| w.stash_drop(&hash)).await
}

/// Make tag `name` at `target` (a hash; `None` for the current commit),
/// annotated when there is a `message`.
#[tauri::command]
pub async fn git_create_tag(project: String, repository: Option<String>, name: String, target: Option<String>, message: Option<String>) -> Result<(), String> {
    let target = StartPoint::parse(target.as_deref())?;
    write_repo(project, repository, move |w| w.create_tag(&name, &target, message.as_deref())).await
}

/// Delete tag `name` here. A copy on a remote stays.
#[tauri::command]
pub async fn git_delete_tag(project: String, repository: Option<String>, name: String) -> Result<(), String> {
    write_repo(project, repository, move |w| w.delete_tag(&name)).await
}

/// The event a network action's progress goes out as.
pub const GIT_PROGRESS_EVENT: &str = "git-progress";

/// One progress event: the project as the window named it, and the step.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct GitProgressEvent<'a> {
    project: &'a str,
    #[serde(flatten)]
    update: &'a ProgressUpdate,
}

/// Sends a network action's progress to the window.
struct WindowProgress {
    app: tauri::AppHandle,
    project: String,
}

impl ProgressSink for WindowProgress {
    fn report(&self, update: &ProgressUpdate) {
        use tauri::Emitter;
        let event = GitProgressEvent {
            project: &self.project,
            update,
        };
        if let Err(e) = self.app.emit(GIT_PROGRESS_EVENT, event) {
            eprintln!("[automatic] could not report git progress: {}", e);
        }
    }
}

fn progress_for(app: tauri::AppHandle, project: &str) -> Arc<dyn ProgressSink> {
    Arc::new(WindowProgress {
        app,
        project: project.to_string(),
    })
}

/// The app never pushes to a remote that is a folder on this computer:
/// that repository's receive-side hooks would run as the user. The user
/// pushes there from the Terminal.
const APP_PUSH_POLICY: PushPolicy = PushPolicy::RefuseLocal;

/// [`git_push`]'s action, with the app's push policy.
fn push_branch(w: &WriteRepo<'_>, request: &PushRequest, progress: &Arc<dyn ProgressSink>) -> Result<PushOutcome, String> {
    w.push(request, APP_PUSH_POLICY, progress)
}

/// [`git_push_tag`]'s action, with the app's push policy.
fn push_one_tag(w: &WriteRepo<'_>, name: &str, remote: Option<&str>, progress: &Arc<dyn ProgressSink>) -> Result<PushOutcome, String> {
    w.push_tag(name, remote, APP_PUSH_POLICY, progress)
}

/// [`git_delete_remote_tag`]'s action, with the app's push policy.
fn delete_tag_on_remote(w: &WriteRepo<'_>, name: &str, remote: &str, progress: &Arc<dyn ProgressSink>) -> Result<PushOutcome, String> {
    w.delete_remote_tag(name, remote, APP_PUSH_POLICY, progress)
}

/// Fetch every remote, or `remote` alone, and prune remote branches that
/// are gone there.
#[tauri::command]
pub async fn git_fetch(app: tauri::AppHandle, project: String, repository: Option<String>, remote: Option<String>) -> Result<(), String> {
    let target = FetchTarget::parse(remote.as_deref())?;
    let progress = progress_for(app, &project);
    write_repo(project, repository, move |w| w.fetch(&target, &progress)).await
}

/// Bring the current branch up to its upstream, after fetching it.
/// `mode` is `fastForward` (the default), `merge` or `rebase`, and says
/// what happens when both sides have commits. A rebase that would rewrite
/// commits other local branches point at runs only with `strand_ok`, which
/// the user gives after seeing those branches; missing means not given.
#[tauri::command]
pub async fn git_pull(app: tauri::AppHandle, project: String, repository: Option<String>, mode: Option<String>, strand_ok: Option<bool>) -> Result<PullOutcome, String> {
    let mode = PullMode::parse(mode.as_deref())?;
    let progress = progress_for(app, &project);
    write_repo(project, repository, move |w| w.pull(mode, strand_ok.unwrap_or(false), &progress)).await
}

/// Push `branch` (the current one when `None`) to `remote` (its upstream
/// or the default when `None`). `track` sets the upstream. `expected`
/// replaces the remote branch only while it is at that commit, after a
/// rejected push named it. With `session`, from the session's checkout,
/// and the session's chat records the push, its refusal or its error.
#[tauri::command]
pub async fn git_push(
    app: tauri::AppHandle,
    project: String,
    session: Option<String>,
    repository: Option<String>,
    branch: Option<String>,
    remote: Option<String>,
    track: bool,
    expected: Option<String>,
) -> Result<PushOutcome, String> {
    let request = PushRequest {
        branch,
        remote,
        track,
        expected,
    };
    let progress = progress_for(app.clone(), &project);
    let named = repository.clone();
    let pushed = write_at(project, session.clone(), repository, move |w| push_branch(w, &request, &progress)).await;
    if let Some(session) = session {
        let event = match &pushed {
            Ok(outcome) => session_git::pushed_event(outcome),
            Err(e) => Some(session_git::failed_event(SessionGitAction::Push, e)),
        };
        if let Some(event) = event {
            super::agent_sessions::record_in_session(&app, &session, event.in_repository(named.as_deref())).await;
        }
    }
    pushed
}

/// Push tag `name` alone to `remote`, or to the default remote.
#[tauri::command]
pub async fn git_push_tag(
    app: tauri::AppHandle,
    project: String,
    repository: Option<String>,
    name: String,
    remote: Option<String>,
) -> Result<PushOutcome, String> {
    let progress = progress_for(app, &project);
    write_repo(project, repository, move |w| push_one_tag(w, &name, remote.as_deref(), &progress)).await
}

/// Delete tag `name` on `remote`. The tag here stays.
#[tauri::command]
pub async fn git_delete_remote_tag(
    app: tauri::AppHandle,
    project: String,
    repository: Option<String>,
    name: String,
    remote: String,
) -> Result<PushOutcome, String> {
    let progress = progress_for(app, &project);
    write_repo(project, repository, move |w| delete_tag_on_remote(w, &name, &remote, &progress)).await
}

// ── Phase 4: merge, rebase, conflicts, history actions and Tools ─────────────

/// The undo log of the checkout `w` writes to, under Automatic's folder.
fn undo_log(top: &std::path::Path) -> Result<UndoLog, String> {
    let folder = crate::core::get_automatic_dir()?.join("git-undo");
    Ok(UndoLog::for_checkout(&folder, top))
}

/// The merge, rebase, cherry-pick or revert in progress, with its
/// conflicted files. `None` inside when there is none.
#[tauri::command]
pub async fn git_operation(project: String, repository: Option<String>) -> Result<Option<Option<OperationState>>, String> {
    read_repo(project, repository, |repo| repo.operation_state()).await
}

/// What merging the local branch `branch` into the current branch, or
/// rebasing it onto the current branch (`action` is `merge` or `rebase`),
/// would do: the commits that come in and the files predicted to conflict.
#[tauri::command]
pub async fn git_integrate_preview(project: String, repository: Option<String>, action: String, branch: String) -> Result<Option<IntegratePreview>, String> {
    let action = IntegrateAction::parse(&action)?;
    read_repo(project, repository, move |repo| repo.integrate_preview(action, &branch)).await
}

/// Merge the local branch `branch` into the current branch. The hashes
/// are the preview's: either branch having moved since is refused.
#[tauri::command]
pub async fn git_merge_branch(project: String, repository: Option<String>, branch: String, branch_head: String, current_head: String) -> Result<IntegrateOutcome, String> {
    write_repo(project, repository, move |w| w.merge_branch(&branch, &branch_head, &current_head)).await
}

/// Rebase the local branch `branch` onto the current branch. The hashes
/// are the preview's. `branch` stays checked out after.
#[tauri::command]
pub async fn git_rebase_branch(project: String, repository: Option<String>, branch: String, branch_head: String, current_head: String) -> Result<IntegrateOutcome, String> {
    write_repo(project, repository, move |w| w.rebase_branch(&branch, &branch_head, &current_head)).await
}

/// Cherry-pick commit `hash` onto the current branch, still at
/// `current_head`. A merge commit needs `mainline`, its parent from 1.
#[tauri::command]
pub async fn git_cherry_pick(project: String, repository: Option<String>, hash: String, mainline: Option<u32>, current_head: String) -> Result<IntegrateOutcome, String> {
    write_repo(project, repository, move |w| w.pick(PickAction::CherryPick, &hash, mainline, &current_head)).await
}

/// Revert commit `hash` on the current branch, still at `current_head`.
/// A merge commit needs `mainline`, its parent from 1.
#[tauri::command]
pub async fn git_revert(project: String, repository: Option<String>, hash: String, mainline: Option<u32>, current_head: String) -> Result<IntegrateOutcome, String> {
    write_repo(project, repository, move |w| w.pick(PickAction::Revert, &hash, mainline, &current_head)).await
}

/// Keep `side` (`ours` or `theirs`) of the conflicted file `path` and mark
/// it resolved. `operation` is the one the user saw in progress.
#[tauri::command]
pub async fn git_keep_side(project: String, repository: Option<String>, operation: String, path: String, side: String) -> Result<(), String> {
    let operation = parse_operation(&operation)?;
    let side = Side::parse(&side)?;
    write_repo(project, repository, move |w| w.keep_side(operation, &path, side)).await
}

/// Mark the conflicted file `path` resolved. Refused while it still holds
/// conflict markers, unless `confirmed`.
#[tauri::command]
pub async fn git_mark_resolved(project: String, repository: Option<String>, operation: String, path: String, confirmed: bool) -> Result<MarkOutcome, String> {
    let operation = parse_operation(&operation)?;
    write_repo(project, repository, move |w| w.mark_resolved(operation, &path, confirmed)).await
}

/// Abort the operation in progress, which must be `operation`.
#[tauri::command]
pub async fn git_abort(project: String, repository: Option<String>, operation: String) -> Result<(), String> {
    let operation = parse_operation(&operation)?;
    write_repo(project, repository, move |w| w.abort_operation(operation)).await
}

/// Continue the operation in progress, which must be `operation`, once no
/// file is in conflict. Takes the commit message git prepared.
#[tauri::command]
pub async fn git_continue(project: String, repository: Option<String>, operation: String) -> Result<IntegrateOutcome, String> {
    let operation = parse_operation(&operation)?;
    write_repo(project, repository, move |w| w.continue_operation(operation)).await
}

/// Skip the commit a cherry-pick or revert (`operation`) stopped on with
/// nothing to commit, and go on with the rest of it.
#[tauri::command]
pub async fn git_skip(project: String, repository: Option<String>, operation: String) -> Result<IntegrateOutcome, String> {
    let operation = parse_operation(&operation)?;
    write_repo(project, repository, move |w| w.skip_operation(operation)).await
}

/// What "Undo last action" would do now. `None` inside when the Git area
/// has made no action in this checkout.
#[tauri::command]
pub async fn git_undo_preview(project: String, repository: Option<String>) -> Result<Option<Option<UndoPreview>>, String> {
    read_repo(project, repository, |repo| {
        let top = repo.write_paths()?.top;
        match undo_log(&top)?.last()? {
            Some(action) => repo.undo_preview(&action).map(Some),
            None => Ok(None),
        }
    })
    .await
}

/// Undo the newest action, which must still be the one recorded `at` that
/// the preview showed.
#[tauri::command]
pub async fn git_undo(project: String, repository: Option<String>, at: String) -> Result<(), String> {
    write_repo(project, repository, move |w| {
        let log = undo_log(w.top())?;
        let last = log
            .last()?
            .filter(|a| a.at == at)
            .ok_or_else(|| "Another git action was made since the preview. Look again before you undo.".to_string())?;
        w.undo(&last)?;
        log.remove_last(&last)
    })
    .await
}

/// The untracked files "Remove untracked files" would delete.
#[tauri::command]
pub async fn git_clean_preview(project: String, repository: Option<String>) -> Result<Option<CleanPreview>, String> {
    read_repo(project, repository, |repo| repo.clean_preview()).await
}

/// Delete exactly `files`, the preview's list. Refused, deleting nothing,
/// when the list changed. Returns how many went.
#[tauri::command]
pub async fn git_clean(project: String, repository: Option<String>, files: Vec<String>) -> Result<usize, String> {
    write_repo(project, repository, move |w| w.clean(&files)).await
}

/// The repository's top `.gitignore`, split around Automatic's block.
#[tauri::command]
pub async fn git_gitignore(project: String, repository: Option<String>) -> Result<Option<GitignoreView>, String> {
    read_repo(project, repository, |repo| repo.gitignore()).await
}

/// Save the top `.gitignore` as `before`, Automatic's `block` unchanged,
/// and `after`. Refused when the file changed since it was read, as
/// `hash` (from `git_gitignore`) shows.
#[tauri::command]
pub async fn git_save_gitignore(project: String, repository: Option<String>, before: String, after: String, block: Option<String>, hash: String) -> Result<(), String> {
    write_repo(project, repository, move |w| w.save_gitignore(&before, &after, block.as_deref(), &hash)).await
}

/// Open the file `path`, from the top of the project's repository, in the
/// editor `editor_id` from `check_installed_editors`. The path must stay
/// inside the repository.
#[tauri::command]
pub async fn git_open_file(app: tauri::AppHandle, project: String, repository: Option<String>, path: String, editor_id: String) -> Result<(), String> {
    let found = read_repo(project, repository, move |repo| {
        crate::core::git_ops::validate::check_repo_path(&path)?;
        let top = std::fs::canonicalize(repo.write_paths()?.top).map_err(|e| format!("Could not find the repository: {}", e))?;
        let file = path.split('/').fold(top.clone(), |acc, part| acc.join(part));
        let real = std::fs::canonicalize(&file).map_err(|e| format!("Could not find {}: {}", path, e))?;
        if !real.starts_with(&top) || !real.is_file() {
            return Err(format!("{path} is not a file inside the repository."));
        }
        let plan = crate::core::plan_open_file_here(&editor_id, &real, &top, None)?;
        Ok((editor_id, real, plan))
    })
    .await?;
    let (editor_id, file, plan) = found.ok_or_else(|| "This project's folder is not in a git repository.".to_string())?;
    crate::core::carry_out_file_plan(plan, &editor_id, &file, &super::agent_sessions::AppFileOpenEffects(&app))
}

// ── Phase 5: direct git actions from agent sessions ──────────────────────────

/// What "Merge to main" from a session would do, and where it runs.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionMergePreview {
    /// The folder the main branch is checked out in, where the merge runs.
    pub folder: String,
    pub preview: IntegratePreview,
}

/// What "Merge" would do in each repository of `session`, which works on
/// several. It merges all of them or none, so one that is blocked or
/// conflicts holds up the rest.
#[tauri::command]
pub async fn git_session_merge_set_preview(project: String, session: String) -> Result<Vec<RepositoryMerge>, String> {
    let store = TrustStore::default_location()?;
    tokio::task::spawn_blocking(move || {
        let set = session_set(&project, &session)?.ok_or(NO_SET)?;
        set_merge::preview_set(&store, &set.record, &set.project, &set.dir)
    })
    .await
    .map_err(|e| format!("Git read task failed: {}", e))?
}

/// Why a command for a session set refuses any other session.
const NO_SET: &str = "This session does not have a worktree of several repositories.";

/// Merge every repository of `session` at the commits `work` names, which
/// [`git_session_merge_set_preview`] returned. Nothing is merged when one
/// cannot. The reply says what became of each, and so does the chat.
/// `move_task`, when given, is the ticked box that changes the status of the
/// session's task once nothing is left to merge.
#[tauri::command]
pub async fn git_session_merge_set(
    app: tauri::AppHandle,
    project: String,
    session: String,
    work: Vec<RepositoryWork>,
    move_task: Option<MoveTask>,
) -> Result<Vec<RepositoryMerge>, String> {
    let (key, id) = (project.clone(), session.clone());
    let merged = run_write(&key, move |cancel| {
        let set = session_set(&project, &session)?.ok_or(NO_SET)?;
        let store = TrustStore::default_location()?;
        set_merge::merge_set(&store, &set.record, &set.project, &set.dir, &work, cancel, with_undo, || true)
    })
    .await;
    match merged {
        Ok(merged) => {
            // `None` only when the claim refuses, and this one never does.
            let merged = merged.ok_or("The merge did not start.")?;
            for event in &merged.events {
                super::agent_sessions::record_in_session(&app, &id, event.clone()).await;
            }
            if merged.all_merged {
                super::task_status::work_merged(&app, &id, &merged.events, move_task).await;
            }
            Ok(merged.repositories)
        }
        Err(e) => {
            super::agent_sessions::record_in_session(&app, &id, session_git::failed_event(SessionGitAction::Merge, &e)).await;
            Err(e)
        }
    }
}

/// What merging `session`'s branch into the main branch would do: the
/// commits that come in and the files predicted to conflict. The merge
/// runs in the folder the main branch is checked out in, and the preview
/// says why it cannot run, such as uncommitted changes there or a folder
/// not trusted for git actions.
#[tauri::command]
pub async fn git_session_merge_preview(project: String, session: String) -> Result<SessionMergePreview, String> {
    let store = TrustStore::default_location()?;
    tokio::task::spawn_blocking(move || {
        let found = project_checkout(&project, Some(&session), None)?;
        let (folder, preview) = session_git::session_merge_preview(&store, &found.checkout, found.merge_hints())?;
        Ok(SessionMergePreview {
            folder: folder.to_string_lossy().into_owned(),
            preview,
        })
    })
    .await
    .map_err(|e| format!("Git read task failed: {}", e))?
}

/// Merge `session`'s branch, still at `branch_head`, into the main branch,
/// still at `main_head`, in the folder the main branch is checked out in.
/// That folder needs its own git trust. The session's chat records a
/// finished merge. `move_task`, when given, is the ticked box that changes
/// the status of the session's task then.
#[tauri::command]
pub async fn git_session_merge(
    app: tauri::AppHandle,
    project: String,
    session: String,
    branch_head: String,
    main_head: String,
    move_task: Option<MoveTask>,
) -> Result<IntegrateOutcome, String> {
    let store = TrustStore::default_location()?;
    let key = project.clone();
    let id = session.clone();
    let merged = run_write(&key, move |cancel| {
        let found = project_checkout(&project, Some(&session), None)?;
        session_git::session_merge(&store, &found.checkout, found.merge_hints(), &branch_head, &main_head, cancel, with_undo)
    })
    .await;
    match merged {
        Ok(merged) => {
            super::agent_sessions::record_in_session(&app, &id, merged.event.clone()).await;
            super::task_status::work_merged(&app, &id, &[merged.event], move_task).await;
            Ok(merged.outcome)
        }
        Err(e) => {
            super::agent_sessions::record_in_session(&app, &id, session_git::failed_event(SessionGitAction::Merge, &e)).await;
            Err(e)
        }
    }
}

/// Keep `folder`'s git trust after a remote change the user made here,
/// when it changed nothing but that remote: record the new fingerprint in
/// place of the one it replaced. Otherwise the folder needs trust again.
/// Returns whether the trust was kept.
fn keep_trust(store: &TrustStore, folder: &std::path::Path, change: &RemoteChange) -> Result<bool, String> {
    match &change.after {
        Some(after) => store.replace_git_fingerprint(folder, &change.before, after),
        None => Ok(false),
    }
}

/// Run a remote change, then keep the folder's trust when [`keep_trust`]
/// allows it.
async fn change_remote<F>(project: String, repository: Option<String>, change: F) -> Result<(), String>
where
    F: FnOnce(&WriteRepo<'_>) -> Result<RemoteChange, String> + Send + 'static,
{
    let store = TrustStore::default_location()?;
    write_repo(project, repository, move |w| {
        let made = change(w)?;
        keep_trust(&store, w.repo().dir(), &made).map(|_| ())
    })
    .await
}

/// Add remote `name` at `url`.
#[tauri::command]
pub async fn git_add_remote(project: String, repository: Option<String>, name: String, url: String) -> Result<(), String> {
    change_remote(project, repository, move |w| w.add_remote(&name, &url)).await
}

/// Set remote `name`'s addresses. `push_url` `None` pushes where it fetches.
#[tauri::command]
pub async fn git_set_remote_urls(project: String, repository: Option<String>, name: String, url: String, push_url: Option<String>) -> Result<(), String> {
    change_remote(project, repository, move |w| w.set_remote_urls(&name, &url, push_url.as_deref())).await
}

/// Rename remote `from` to `to`; git moves its remote branches and settings.
#[tauri::command]
pub async fn git_rename_remote(project: String, repository: Option<String>, from: String, to: String) -> Result<(), String> {
    change_remote(project, repository, move |w| w.rename_remote(&from, &to)).await
}

/// Remove remote `name` and its remote branches here.
#[tauri::command]
pub async fn git_remove_remote(project: String, repository: Option<String>, name: String) -> Result<(), String> {
    change_remote(project, repository, move |w| w.remove_remote(&name)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::git_ops::write::progress::NoProgress;
    use std::path::Path;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) {
        let out = Command::new("git")
            .args(args)
            .current_dir(dir)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .output()
            .expect("run git");
        assert!(out.status.success(), "git {:?}: {}", args, String::from_utf8_lossy(&out.stderr));
    }

    #[tokio::test]
    async fn a_write_that_waits_its_turn_does_not_run_while_another_does() {
        let name = format!("busy-{}", uuid::Uuid::new_v4());
        let project = crate::core::Project { name: name.clone(), ..Default::default() };
        crate::core::save_project(&name, &serde_json::to_string(&project).unwrap()).unwrap();
        let running = RUNNING.try_start(crate::core::canonical_project_ident(&name).unwrap()).expect("nothing runs");
        let held = run_write_unless_busy(&name, |_| -> Result<(), String> { panic!("the job must not run") }).await;
        assert_eq!(held, Ok(None));
        let refused = run_write(&name, |_| -> Result<(), String> { panic!("the job must not run") }).await;
        assert_eq!(refused, Err(ALREADY_RUNNING.to_string()));
        drop(running);
        assert_eq!(run_write_unless_busy(&name, |_| Ok(7)).await, Ok(Some(7)));
        assert_eq!(run_write_unless_busy(&name, |_| Ok(8)).await, Ok(Some(8)), "the turn is given back");
    }

    /// Register a project at `dir` and return its name.
    fn registered(dir: &Path) -> String {
        let name = format!("repos-{}", uuid::Uuid::new_v4());
        let project = crate::core::Project { name: name.clone(), directory: dir.to_string_lossy().into_owned(), ..Default::default() };
        crate::core::save_project(&name, &serde_json::to_string(&project).unwrap()).unwrap();
        name
    }

    #[tokio::test]
    async fn a_command_reads_only_the_repository_it_names() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(tmp.path()).unwrap();
        for name in ["crm", "web"] {
            std::fs::create_dir_all(root.join(name)).unwrap();
            git(&root.join(name), &["init", "-q", "-b", &format!("{name}-main")]);
        }
        std::fs::write(root.join("crm/only-crm.txt"), "x").unwrap();
        let project = registered(&root);
        let found = git_repositories(project.clone()).await.unwrap();
        assert_eq!(found, ProjectRepositories { project_is_repository: false, repositories: vec!["crm".into(), "web".into()] });

        let status = |repository: Option<&str>| git_status(project.clone(), None, repository.map(str::to_string));
        assert!(status(None).await.unwrap().is_none(), "the folder itself has no repository");
        let crm = status(Some("crm")).await.unwrap().unwrap();
        let web = status(Some("web")).await.unwrap().unwrap();
        assert_eq!((crm.branch.as_deref(), web.branch.as_deref()), (Some("crm-main"), Some("web-main")));
        assert!(status(Some("../crm")).await.unwrap_err().contains("is not a git repository in"));

        // An untrusted repository refuses a write, whatever its sibling is.
        let refused = git_stage(project.clone(), None, Some("crm".into()), None).await.unwrap_err();
        assert!(!refused.is_empty());
        let staged = Command::new("git").args(["diff", "--cached", "--name-only"]).current_dir(root.join("crm")).output().unwrap();
        assert!(staged.stdout.is_empty(), "nothing was staged");
    }

    #[tokio::test]
    async fn a_project_that_is_a_repository_offers_no_choice() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(tmp.path()).unwrap();
        std::fs::create_dir_all(root.join("part/vendored")).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        git(&root.join("part/vendored"), &["init", "-q"]);
        for dir in [root.clone(), root.join("part")] {
            let found = git_repositories(registered(&dir)).await.unwrap();
            assert_eq!(found, ProjectRepositories { project_is_repository: true, repositories: Vec::new() }, "{}", dir.display());
        }
    }

    /// The app's push, tag push and remote tag delete refuse every address
    /// git treats as a folder on this computer, including one that only
    /// becomes local through `insteadOf` or `pushInsteadOf`.
    #[test]
    fn the_apps_push_actions_refuse_every_local_remote_form() {
        if !crate::core::git_guard::git_available() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(tmp.path()).unwrap();
        let root = base.join("app");
        std::fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        for (key, value) in [("user.name", "T"), ("user.email", "t@example.com"), ("commit.gpgSign", "false"), ("core.hooksPath", ".git/hooks")] {
            git(&root, &["config", key, value]);
        }
        git(&root, &["commit", "-q", "--allow-empty", "--no-verify", "-m", "one"]);
        git(&root, &["tag", "v1"]);
        let bare = base.join("up.git");
        git(&base, &["init", "-q", "--bare", "-b", "main", bare.to_str().unwrap()]);
        let abs = bare.to_str().unwrap().to_string();
        let escaped = abs.replace("up.git", "%75p.git");
        let forms = [
            abs.clone(),
            "../up.git".to_string(),
            format!("file://{abs}"),
            format!("FILE://{escaped}"),
            format!("file:{abs}"),
            "~/no-such-repo.git".to_string(),
        ];
        let progress: Arc<dyn ProgressSink> = Arc::new(NoProgress);
        let check = |label: &str| {
            let repo = GitRepo::open(&root).unwrap().unwrap();
            let w = repo.for_writes(|_| Ok(true), CancelFlag::default()).unwrap();
            let request = PushRequest {
                remote: Some("origin".into()),
                track: true,
                ..PushRequest::default()
            };
            for err in [
                push_branch(&w, &request, &progress).unwrap_err(),
                push_one_tag(&w, "v1", Some("origin"), &progress).unwrap_err(),
                delete_tag_on_remote(&w, "v1", "origin", &progress).unwrap_err(),
            ] {
                assert!(err.contains("Use the Terminal button"), "{label}: {err}");
            }
        };
        git(&root, &["remote", "add", "origin", "https://example.invalid/r.git"]);
        for form in &forms {
            git(&root, &["remote", "set-url", "origin", form]);
            check(form);
        }
        // An address that git rewrites to a local folder.
        git(&root, &["remote", "set-url", "origin", "https://example.invalid/r.git"]);
        git(&root, &["config", &format!("url.{abs}.insteadOf"), "https://example.invalid/"]);
        check("insteadOf");
        git(&root, &["config", "--remove-section", &format!("url.{abs}")]);
        git(&root, &["config", &format!("url.{abs}.pushInsteadOf"), "https://example.invalid/"]);
        check("pushInsteadOf");
        // Nothing reached the bare repository.
        let out = Command::new("git").args(["for-each-ref"]).current_dir(&bare).output().unwrap();
        assert!(out.stdout.is_empty(), "{}", String::from_utf8_lossy(&out.stdout));
    }

    #[test]
    fn a_second_write_in_the_same_project_is_refused_while_one_runs() {
        static WRITES: RunningWrites = RunningWrites(Mutex::new(BTreeMap::new()));
        let (first, cancel) = WRITES.start("project-a".into()).unwrap();
        let err = WRITES.start("project-a".into()).err().expect("refused");
        assert!(err.contains("Another git action is running"), "{}", err);
        // Another project is not held up.
        let other = WRITES.start("project-b".into()).unwrap();
        WRITES.cancel("project-a");
        assert!(cancel.is_cancelled());
        drop(first);
        drop(other);
        assert!(WRITES.start("project-a".into()).is_ok(), "the entry goes when the write ends");
    }
}
