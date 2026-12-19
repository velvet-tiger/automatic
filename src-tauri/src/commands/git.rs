//! Commands for the Git area: thin wrappers over `core::git_ops`.
//!
//! Each resolves the project from the registry, never from a folder the
//! caller names, so a command cannot be pointed at an arbitrary path. Git
//! runs on a blocking worker. Each read returns `None` when git is not
//! installed or the project folder is not in a git repository.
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

use crate::core::git_ops::branches::Branches;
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
use crate::core::git_ops::write::undo::{commit_summary, LoggedAction, MoveAction, Recorded, UndoLog, UndoPreview};
use crate::core::git_ops::write::progress::{ProgressSink, ProgressUpdate};
use crate::core::git_ops::write::remotes::RemoteChange;
use crate::core::git_ops::write::{CancelFlag, WriteRepo};
use crate::core::git_ops::GitRepo;
use crate::agent_sessions::trust::{FolderTrust, TrustStore};

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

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
    /// The folder was trusted for git actions, but Automatic's check now
    /// covers more settings than when it was, so it needs trust again.
    /// When set, `changed` is false: the repository may not have changed.
    pub check_changed: bool,
    /// The folder's agent trust. Trusting for git actions trusts the folder
    /// for agent sessions too when it is not already.
    pub folder: FolderTrust,
    /// What git actions would run.
    pub git: GitTrustScan,
}

/// Whether git actions may run in `project`'s folder, and what they would
/// run there.
#[tauri::command]
pub async fn git_trust(project: String) -> Result<Option<GitTrustState>, String> {
    let store = TrustStore::default_location()?;
    read_repo(project, move |repo| {
        let git = repo.trust_scan()?;
        let folder = store.folder_trust(repo.dir())?;
        let trusted = store.is_git_trusted(repo.dir(), &git.fingerprint)?;
        let check_changed = !trusted && store.git_record_outdated(repo.dir())?;
        let changed = !trusted && !check_changed && store.git_recorded(repo.dir())?;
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

/// Trust `project`'s folder for git actions. `git_fingerprint` is the one
/// [`git_trust`] returned; `settings_fingerprint` is its folder's, needed
/// when the folder is not yet trusted for agent sessions. Fails when either
/// changed since.
#[tauri::command]
pub async fn git_trust_folder(
    project: String,
    settings_fingerprint: Option<String>,
    git_fingerprint: String,
) -> Result<(), String> {
    let store = TrustStore::default_location()?;
    let done = read_repo(project, move |repo| {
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
        store.trust_git(repo.dir(), settings_fingerprint.as_deref(), &now.fingerprint)
    })
    .await?;
    done.ok_or_else(|| "This project's folder is not in a git repository.".to_string())
}

/// The writes running now, by project, each with the flag that stops it.
/// Taken only to add, find or remove an entry, never while git runs.
struct RunningWrites(Mutex<BTreeMap<String, CancelFlag>>);

static RUNNING: RunningWrites = RunningWrites(Mutex::new(BTreeMap::new()));

impl RunningWrites {
    fn map(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, CancelFlag>> {
        // A panic while holding it left the map whole: each change is one call.
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Record a write for `key`, or refuse when one already runs there.
    fn start(&'static self, key: String) -> Result<(RunningEntry, CancelFlag), String> {
        let mut map = self.map();
        if map.contains_key(&key) {
            return Err("Another git action is running in this project. Wait for it to finish.".into());
        }
        let cancel = CancelFlag::default();
        map.insert(key.clone(), cancel.clone());
        Ok((RunningEntry { writes: self, key }, cancel))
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

/// Run `write` on `project`'s repository, on a blocking worker, after the
/// trust check. Refused while another write runs for the same project.
async fn write_repo<T, F>(project: String, write: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&WriteRepo<'_>) -> Result<T, String> + Send + 'static,
{
    let key = crate::core::canonical_project_ident(&project)?;
    let (entry, cancel) = RUNNING.start(key)?;
    let store = TrustStore::default_location()?;
    let result = tokio::task::spawn_blocking(move || {
        let Some(repo) = open_project_repo(&project)? else {
            return Err("This project's folder is not in a git repository, or git is not installed.".to_string());
        };
        let folder = repo.dir().to_path_buf();
        let writer = repo.for_writes(|fingerprint| store.is_git_trusted(&folder, fingerprint), cancel)?;
        write(&writer)
    })
    .await
    .map_err(|e| format!("Git action failed: {}", e))?;
    drop(entry);
    result
}

/// Stop the git action running in `project`, if one is. Its command then
/// fails with "You stopped ...".
#[tauri::command]
pub fn git_cancel(project: String) -> Result<(), String> {
    let key = crate::core::canonical_project_ident(&project)?;
    RUNNING.cancel(&key);
    Ok(())
}

/// Stage `paths`, or every change when `paths` is `None`.
#[tauri::command]
pub async fn git_stage(project: String, paths: Option<Vec<String>>) -> Result<(), String> {
    write_repo(project, move |w| w.stage(paths.as_deref())).await
}

/// Unstage `paths`, or everything when `paths` is `None`.
#[tauri::command]
pub async fn git_unstage(project: String, paths: Option<Vec<String>>) -> Result<(), String> {
    write_repo(project, move |w| w.unstage(paths.as_deref())).await
}

/// Throw away the unstaged changes to `path`. An untracked file is deleted.
#[tauri::command]
pub async fn git_discard(project: String, path: String, untracked: bool) -> Result<(), String> {
    write_repo(project, move |w| w.discard(&path, untracked)).await
}

/// Commit the staged changes, or change the last commit when `amend`.
#[tauri::command]
pub async fn git_commit(project: String, message: String, amend: bool) -> Result<CommitResult, String> {
    write_repo(project, move |w| {
        let before = w.repo().resolve("HEAD")?;
        let branch = w.repo().head_branch()?;
        let done = w.commit(&message, amend)?;
        if let Some(branch) = branch {
            let action = if amend { MoveAction::Amend } else { MoveAction::Commit };
            record(
                w,
                Recorded::BranchMoved {
                    action,
                    branch,
                    before,
                    after: done.hash.clone(),
                },
                commit_summary(action, &message),
            );
        }
        Ok(done)
    })
    .await
}

/// What "Change the last commit" would change. `None` inside when there is
/// no commit yet.
#[tauri::command]
pub async fn git_amend_info(project: String) -> Result<Option<Option<AmendInfo>>, String> {
    read_repo(project, |repo| repo.amend_info()).await
}

/// A commit message for the staged changes, written by the active agent.
#[tauri::command]
pub async fn git_ai_commit_message(project: String) -> Result<String, String> {
    let staged = read_repo(project, |repo| repo.staged_summary())
        .await?
        .ok_or_else(|| "This project's folder is not in a git repository.".to_string())?;
    crate::core::ai_generate::generate_commit_message(&staged).await
}

/// Make branch `name` at `start` (a hash or full ref; `None` for the
/// current commit), and switch to it when `switch`. `changes` (`bring` or
/// `stash`) says what happens to uncommitted changes when switching.
#[tauri::command]
pub async fn git_create_branch(
    project: String,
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
    write_repo(project, move |w| {
        w.create_branch(&name, &start, switch)?;
        if let Some(at) = w.repo().resolve(&format!("refs/heads/{name}"))? {
            let summary = format!("New branch {name}");
            record(w, Recorded::BranchCreated { name, at }, summary);
        }
        Ok(())
    })
    .await
}

/// Switch to the local branch `name`. `changes` is `bring` or `stash`.
#[tauri::command]
pub async fn git_switch_branch(project: String, name: String, changes: String) -> Result<(), String> {
    let changes = SwitchChanges::parse(&changes)?;
    write_repo(project, move |w| w.switch_branch(&name, changes)).await
}

/// Check out the remote branch `remote_ref` as the new local branch `local`
/// that tracks it. `changes` is `bring` or `stash`.
#[tauri::command]
pub async fn git_checkout_remote(project: String, remote_ref: String, local: String, changes: Option<String>) -> Result<(), String> {
    let changes = SwitchChanges::parse(changes.as_deref().unwrap_or("bring"))?;
    write_repo(project, move |w| w.checkout_remote(&remote_ref, &local, changes)).await
}

/// Rename the local branch `from` to `to`.
#[tauri::command]
pub async fn git_rename_branch(project: String, from: String, to: String) -> Result<(), String> {
    write_repo(project, move |w| {
        w.rename_branch(&from, &to)?;
        if let Some(at) = w.repo().resolve(&format!("refs/heads/{to}"))? {
            let summary = format!("Rename {from} to {to}");
            record(w, Recorded::BranchRenamed { from, to, at }, summary);
        }
        Ok(())
    })
    .await
}

/// Delete the local branch `name`. Without `force`, a branch that is not
/// merged is kept and the reply says `notMerged`.
#[tauri::command]
pub async fn git_delete_branch(project: String, name: String, force: bool) -> Result<DeleteOutcome, String> {
    write_repo(project, move |w| {
        let at = w.repo().resolve(&format!("refs/heads/{name}"))?;
        let outcome = w.delete_branch(&name, force)?;
        if let (DeleteOutcome::Deleted, Some(at)) = (outcome, at) {
            let summary = format!("Delete branch {name}");
            record(w, Recorded::BranchDeleted { name, at }, summary);
        }
        Ok(outcome)
    })
    .await
}

/// Stash the working tree's changes. Returns the stash's hash.
#[tauri::command]
pub async fn git_stash_push(project: String, message: Option<String>, include_untracked: bool) -> Result<String, String> {
    write_repo(project, move |w| w.stash_push(message.as_deref(), include_untracked)).await
}

#[tauri::command]
pub async fn git_stash_apply(project: String, hash: String) -> Result<(), String> {
    write_repo(project, move |w| w.stash_apply(&hash)).await
}

/// Apply the stash, then drop it.
#[tauri::command]
pub async fn git_stash_pop(project: String, hash: String) -> Result<(), String> {
    write_repo(project, move |w| w.stash_pop(&hash)).await
}

/// Drop the stash with commit `hash`.
#[tauri::command]
pub async fn git_stash_drop(project: String, hash: String) -> Result<(), String> {
    write_repo(project, move |w| {
        let slot = w.repo().find_stash(&hash)?;
        w.stash_drop(&hash)?;
        let message = slot.subject.clone();
        record(
            w,
            Recorded::StashDropped { hash: slot.hash, message: slot.subject },
            format!("Drop stash \"{message}\""),
        );
        Ok(())
    })
    .await
}

/// Make tag `name` at `target` (a hash; `None` for the current commit),
/// annotated when there is a `message`.
#[tauri::command]
pub async fn git_create_tag(project: String, name: String, target: Option<String>, message: Option<String>) -> Result<(), String> {
    let target = StartPoint::parse(target.as_deref())?;
    write_repo(project, move |w| {
        w.create_tag(&name, &target, message.as_deref())?;
        if let Some(object) = w.repo().resolve(&format!("refs/tags/{name}"))? {
            let summary = format!("New tag {name}");
            record(w, Recorded::TagCreated { name, object }, summary);
        }
        Ok(())
    })
    .await
}

/// Delete tag `name` here. A copy on a remote stays.
#[tauri::command]
pub async fn git_delete_tag(project: String, name: String) -> Result<(), String> {
    write_repo(project, move |w| {
        let object = w.repo().resolve(&format!("refs/tags/{name}"))?;
        w.delete_tag(&name)?;
        if let Some(object) = object {
            let summary = format!("Delete tag {name}");
            record(w, Recorded::TagDeleted { name, object }, summary);
        }
        Ok(())
    })
    .await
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
pub async fn git_fetch(app: tauri::AppHandle, project: String, remote: Option<String>) -> Result<(), String> {
    let target = FetchTarget::parse(remote.as_deref())?;
    let progress = progress_for(app, &project);
    write_repo(project, move |w| w.fetch(&target, &progress)).await
}

/// Bring the current branch up to its upstream, after fetching it.
/// `mode` is `fastForward` (the default), `merge` or `rebase`, and says
/// what happens when both sides have commits.
#[tauri::command]
pub async fn git_pull(app: tauri::AppHandle, project: String, mode: Option<String>) -> Result<PullOutcome, String> {
    let mode = PullMode::parse(mode.as_deref())?;
    let progress = progress_for(app, &project);
    write_repo(project, move |w| {
        let outcome = w.pull(mode, &progress)?;
        let branch = w.repo().head_branch()?;
        let moved = match (&outcome, branch) {
            (PullOutcome::Merged { from, to }, Some(branch)) => Some((MoveAction::Merge, branch, from, to)),
            (PullOutcome::Rebased { from, to }, Some(branch)) => Some((MoveAction::Rebase, branch, from, to)),
            _ => None,
        };
        if let Some((action, branch, from, to)) = moved {
            let summary = format!("Pull into {branch} with a {}", if action == MoveAction::Merge { "merge" } else { "rebase" });
            record(
                w,
                Recorded::BranchMoved { action, branch, before: Some(from.clone()), after: to.clone() },
                summary,
            );
        }
        Ok(outcome)
    })
    .await
}

/// Push `branch` (the current one when `None`) to `remote` (its upstream
/// or the default when `None`). `track` sets the upstream. `expected`
/// replaces the remote branch only while it is at that commit, after a
/// rejected push named it.
#[tauri::command]
pub async fn git_push(
    app: tauri::AppHandle,
    project: String,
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
    let progress = progress_for(app, &project);
    write_repo(project, move |w| push_branch(w, &request, &progress)).await
}

/// Push tag `name` alone to `remote`, or to the default remote.
#[tauri::command]
pub async fn git_push_tag(
    app: tauri::AppHandle,
    project: String,
    name: String,
    remote: Option<String>,
) -> Result<PushOutcome, String> {
    let progress = progress_for(app, &project);
    write_repo(project, move |w| push_one_tag(w, &name, remote.as_deref(), &progress)).await
}

/// Delete tag `name` on `remote`. The tag here stays.
#[tauri::command]
pub async fn git_delete_remote_tag(
    app: tauri::AppHandle,
    project: String,
    name: String,
    remote: String,
) -> Result<PushOutcome, String> {
    let progress = progress_for(app, &project);
    write_repo(project, move |w| delete_tag_on_remote(w, &name, &remote, &progress)).await
}

// ── Phase 4: merge, rebase, conflicts, history actions and Tools ─────────────

/// The undo log of the checkout `w` writes to, under Automatic's folder.
fn undo_log(top: &std::path::Path) -> Result<UndoLog, String> {
    let folder = crate::core::get_automatic_dir()?.join("git-undo");
    Ok(UndoLog::for_checkout(&folder, top))
}

/// Record an action the Git area made, for Undo. The action already ran,
/// so a log that cannot be written must not turn it into a failure: the
/// only loss is that Undo cannot reverse it, and the console says why.
fn record(w: &WriteRepo<'_>, action: Recorded, summary: String) {
    let logged = undo_log(w.top()).and_then(|log| log.record(LoggedAction::now(action, summary)));
    if let Err(e) = logged {
        eprintln!("[automatic] git: could not record the action for Undo: {}", e);
    }
}

/// Record a merge, rebase, cherry-pick or revert that finished.
fn record_outcome(w: &WriteRepo<'_>, outcome: &IntegrateOutcome, summary: String) {
    if let IntegrateOutcome::Done { operation, branch, before, after } = outcome {
        record(
            w,
            Recorded::BranchMoved {
                action: MoveAction::for_operation(*operation),
                branch: branch.clone(),
                before: Some(before.clone()),
                after: after.clone(),
            },
            summary,
        );
    }
}

/// The merge, rebase, cherry-pick or revert in progress, with its
/// conflicted files. `None` inside when there is none.
#[tauri::command]
pub async fn git_operation(project: String) -> Result<Option<Option<OperationState>>, String> {
    read_repo(project, |repo| repo.operation_state()).await
}

/// What merging the local branch `branch` into the current branch, or
/// rebasing it onto the current branch (`action` is `merge` or `rebase`),
/// would do: the commits that come in and the files predicted to conflict.
#[tauri::command]
pub async fn git_integrate_preview(project: String, action: String, branch: String) -> Result<Option<IntegratePreview>, String> {
    let action = IntegrateAction::parse(&action)?;
    read_repo(project, move |repo| repo.integrate_preview(action, &branch)).await
}

/// Merge the local branch `branch` into the current branch. The hashes
/// are the preview's: either branch having moved since is refused.
#[tauri::command]
pub async fn git_merge_branch(project: String, branch: String, branch_head: String, current_head: String) -> Result<IntegrateOutcome, String> {
    write_repo(project, move |w| {
        let outcome = w.merge_branch(&branch, &branch_head, &current_head)?;
        record_outcome(w, &outcome, format!("Merge {branch}"));
        Ok(outcome)
    })
    .await
}

/// Rebase the local branch `branch` onto the current branch. The hashes
/// are the preview's. `branch` stays checked out after.
#[tauri::command]
pub async fn git_rebase_branch(project: String, branch: String, branch_head: String, current_head: String) -> Result<IntegrateOutcome, String> {
    write_repo(project, move |w| {
        let onto = w.repo().head_branch()?.unwrap_or_else(|| "the current branch".into());
        let outcome = w.rebase_branch(&branch, &branch_head, &current_head)?;
        record_outcome(w, &outcome, format!("Rebase {branch} onto {onto}"));
        Ok(outcome)
    })
    .await
}

/// Cherry-pick commit `hash` onto the current branch, still at
/// `current_head`. A merge commit needs `mainline`, its parent from 1.
#[tauri::command]
pub async fn git_cherry_pick(project: String, hash: String, mainline: Option<u32>, current_head: String) -> Result<IntegrateOutcome, String> {
    write_repo(project, move |w| {
        let outcome = w.pick(PickAction::CherryPick, &hash, mainline, &current_head)?;
        record_outcome(w, &outcome, format!("Cherry-pick {}", &hash[..hash.len().min(7)]));
        Ok(outcome)
    })
    .await
}

/// Revert commit `hash` on the current branch, still at `current_head`.
/// A merge commit needs `mainline`, its parent from 1.
#[tauri::command]
pub async fn git_revert(project: String, hash: String, mainline: Option<u32>, current_head: String) -> Result<IntegrateOutcome, String> {
    write_repo(project, move |w| {
        let outcome = w.pick(PickAction::Revert, &hash, mainline, &current_head)?;
        record_outcome(w, &outcome, format!("Revert {}", &hash[..hash.len().min(7)]));
        Ok(outcome)
    })
    .await
}

/// Keep `side` (`ours` or `theirs`) of the conflicted file `path` and mark
/// it resolved. `operation` is the one the user saw in progress.
#[tauri::command]
pub async fn git_keep_side(project: String, operation: String, path: String, side: String) -> Result<(), String> {
    let operation = parse_operation(&operation)?;
    let side = Side::parse(&side)?;
    write_repo(project, move |w| w.keep_side(operation, &path, side)).await
}

/// Mark the conflicted file `path` resolved. Refused while it still holds
/// conflict markers, unless `confirmed`.
#[tauri::command]
pub async fn git_mark_resolved(project: String, operation: String, path: String, confirmed: bool) -> Result<MarkOutcome, String> {
    let operation = parse_operation(&operation)?;
    write_repo(project, move |w| w.mark_resolved(operation, &path, confirmed)).await
}

/// Abort the operation in progress, which must be `operation`.
#[tauri::command]
pub async fn git_abort(project: String, operation: String) -> Result<(), String> {
    let operation = parse_operation(&operation)?;
    write_repo(project, move |w| w.abort_operation(operation)).await
}

/// Continue the operation in progress, which must be `operation`, once no
/// file is in conflict. Takes the commit message git prepared.
#[tauri::command]
pub async fn git_continue(project: String, operation: String) -> Result<IntegrateOutcome, String> {
    let operation = parse_operation(&operation)?;
    write_repo(project, move |w| {
        let outcome = w.continue_operation(operation)?;
        let summary = match &outcome {
            IntegrateOutcome::Done { operation, branch, .. } => format!(
                "Finish the {} on {branch}",
                crate::core::git_ops::write::integrate::operation_word(*operation)
            ),
            _ => String::new(),
        };
        record_outcome(w, &outcome, summary);
        Ok(outcome)
    })
    .await
}

/// What "Undo last action" would do now. `None` inside when the Git area
/// has made no action in this checkout.
#[tauri::command]
pub async fn git_undo_preview(project: String) -> Result<Option<Option<UndoPreview>>, String> {
    read_repo(project, |repo| {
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
pub async fn git_undo(project: String, at: String) -> Result<(), String> {
    write_repo(project, move |w| {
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
pub async fn git_clean_preview(project: String) -> Result<Option<CleanPreview>, String> {
    read_repo(project, |repo| repo.clean_preview()).await
}

/// Delete exactly `files`, the preview's list. Refused, deleting nothing,
/// when the list changed. Returns how many went.
#[tauri::command]
pub async fn git_clean(project: String, files: Vec<String>) -> Result<usize, String> {
    write_repo(project, move |w| w.clean(&files)).await
}

/// The repository's top `.gitignore`, split around Automatic's block.
#[tauri::command]
pub async fn git_gitignore(project: String) -> Result<Option<GitignoreView>, String> {
    read_repo(project, |repo| repo.gitignore()).await
}

/// Save the top `.gitignore` as `before`, Automatic's `block` unchanged,
/// and `after`. Refused when the block changed since it was read.
#[tauri::command]
pub async fn git_save_gitignore(project: String, before: String, after: String, block: Option<String>) -> Result<(), String> {
    write_repo(project, move |w| w.save_gitignore(&before, &after, block.as_deref())).await
}

/// Open the file `path`, from the top of the project's repository, in the
/// editor `editor_id` from `check_installed_editors`. The path must stay
/// inside the repository.
#[tauri::command]
pub async fn git_open_file(app: tauri::AppHandle, project: String, path: String, editor_id: String) -> Result<(), String> {
    let found = read_repo(project, move |repo| {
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
async fn change_remote<F>(project: String, change: F) -> Result<(), String>
where
    F: FnOnce(&WriteRepo<'_>) -> Result<RemoteChange, String> + Send + 'static,
{
    let store = TrustStore::default_location()?;
    write_repo(project, move |w| {
        let made = change(w)?;
        keep_trust(&store, w.repo().dir(), &made).map(|_| ())
    })
    .await
}

/// Add remote `name` at `url`.
#[tauri::command]
pub async fn git_add_remote(project: String, name: String, url: String) -> Result<(), String> {
    change_remote(project, move |w| w.add_remote(&name, &url)).await
}

/// Set remote `name`'s addresses. `push_url` `None` pushes where it fetches.
#[tauri::command]
pub async fn git_set_remote_urls(project: String, name: String, url: String, push_url: Option<String>) -> Result<(), String> {
    change_remote(project, move |w| w.set_remote_urls(&name, &url, push_url.as_deref())).await
}

/// Rename remote `from` to `to`; git moves its remote branches and settings.
#[tauri::command]
pub async fn git_rename_remote(project: String, from: String, to: String) -> Result<(), String> {
    change_remote(project, move |w| w.rename_remote(&from, &to)).await
}

/// Remove remote `name` and its remote branches here.
#[tauri::command]
pub async fn git_remove_remote(project: String, name: String) -> Result<(), String> {
    change_remote(project, move |w| w.remove_remote(&name)).await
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
