//! Commands and steps for agent sessions that work on several repositories
//! of one project folder. Such a session runs in a session set
//! ([`crate::sync::create_session_set`]), with a worktree per repository.
//!
//! Each repository goes through the code for a session with one worktree, by
//! way of [`SessionRecord::for_repository`], so its checks for lost work and
//! its trust are the same. Trust is kept per folder: the set folder, each
//! worktree and each main checkout have their own, and trusting one
//! repository says nothing about another.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use super::agent_sessions::{
    change_record_if_saved, blocking, change_saved_record, folder_in_use_now, load_saved_record, other_branch_notice, project_folder,
    record_saved_event, refuse_pull_request_branch, remove_checkout_of, repository_now, take_restored_worktree, review_needed, worktree_gone,
    worktree_review, ArchiveCleanup,
};
use crate::agent_sessions::events::SessionEvent;
use crate::agent_sessions::folder_git::ShownFolder;
use crate::agent_sessions::registry::SessionRegistry;
use crate::agent_sessions::transcript::{SessionRecord, SessionRepository, TranscriptStore};
use crate::agent_sessions::trust::{differing_settings_files, FolderTrust, TrustStore};
use crate::agent_sessions::AgentKind;
use crate::core::Project;
use crate::orchestrators::Hub;
use crate::sync::{CreatedSet, SetFolderRemoval};

/// The trust of one folder of a set, for the review before a session starts.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetFolderTrust {
    /// The repository, or `None` for the set folder itself.
    pub repository: Option<String>,
    pub trust: FolderTrust,
}

/// A set made for a session, and whether a session may start there.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSet {
    #[serde(flatten)]
    created: CreatedSet,
    /// One for the set folder, then one per repository it was made with.
    trust: Vec<SetFolderTrust>,
}

/// The review of one folder of a set the user accepted.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShownSetFolder {
    repository: Option<String>,
    shown: ShownFolder,
    /// The review of the folder it was made from, when that was shown.
    shown_project: Option<ShownFolder>,
}

/// The set a session starts in, as [`agent_session_create_set`] returned it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartSet {
    folder: String,
    branch: String,
    repositories: Vec<StartSetRepository>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartSetRepository {
    name: String,
    #[serde(default)]
    start_branch: Option<String>,
}

impl StartSet {
    /// The set folder and its repositories as they are now, before the agent
    /// starts. Every folder is worked out from the names here and checked to
    /// be a worktree of `project`, whose folder is `project_dir`. Blocks.
    pub(super) fn read(self, project_dir: &Path, project: &str) -> Result<(PathBuf, Vec<SessionRepository>), String> {
        let set = crate::sync::session_set_of(project_dir, Path::new(&self.folder))?;
        if self.repositories.is_empty() {
            return Err("Choose at least one repository.".to_string());
        }
        let repositories = self
            .repositories
            .into_iter()
            .map(|repository| {
                let (folder, _) = set_worktree(project_dir, &set, &repository.name)?;
                let worktree = Some((self.branch.clone(), repository.start_branch));
                Ok(repository_now(repository.name, &folder, worktree, project))
            })
            .collect::<Result<_, String>>()?;
        Ok((set, repositories))
    }
}

/// The worktree of repository `name` in `set`, and that repository's main
/// checkout. Refused for a name that is not a repository in `project_dir`,
/// and for a folder that is not its worktree.
fn set_worktree(project_dir: &Path, set: &Path, name: &str) -> Result<(PathBuf, PathBuf), String> {
    let root = canonical(project_dir)?;
    let main = crate::core::project_repository(&root, Some(name))?;
    let worktree = canonical(&set.join(name))?;
    if !crate::core::is_session_set_worktree(&root, &worktree) {
        return Err(format!("{} is not a worktree of {}", worktree.display(), crate::sync::shown_path(name)));
    }
    Ok((worktree, main))
}

fn canonical(path: &Path) -> Result<PathBuf, String> {
    std::fs::canonicalize(path).map_err(|e| format!("Could not find the folder {}: {}", path.display(), e))
}

fn read_parsed(project: &str) -> Result<Project, String> {
    crate::agent_sessions::rail::read_project(&crate::core::canonical_project_ident(project)?)
}

/// Create a session set on the new branch `branch` with a worktree of each
/// of `repositories`, names `agent_session_worktree_repositories` listed. A
/// folder is trusted without asking only when it adds nothing to the trusted
/// folder it was made from. `trust` is what the user must review otherwise.
#[tauri::command]
pub async fn agent_session_create_set(
    project: String,
    branch: String,
    repositories: Vec<String>,
    agent: Option<String>,
) -> Result<SessionSet, String> {
    let kind = agent.as_deref().map(AgentKind::parse).transpose()?;
    blocking(move || create_set(&project, &branch, &repositories, kind, &TrustStore::default_location()?)).await
}

fn create_set(
    project: &str,
    branch: &str,
    repositories: &[String],
    kind: Option<AgentKind>,
    trust: &TrustStore,
) -> Result<SessionSet, String> {
    refuse_pull_request_branch(branch)?;
    let project_dir = project_folder(project)?;
    let created = crate::sync::create_session_set(&read_parsed(project)?, repositories, branch)?;
    let set = PathBuf::from(&created.folder);
    // Trust is keyed by path, and an earlier set may have been here.
    trust.forget(&set)?;
    trust.trust_matching_worktree(&project_dir, &set)?;
    let names: Vec<&str> = created.repositories.iter().map(|r| r.name.as_str()).collect();
    trust_matching(trust, &project_dir, &set, &names)?;
    let trust = set_review(trust, &project_dir, &set, &names, kind)?;
    Ok(SessionSet { created, trust })
}

/// Trust the new worktrees `names` in `set` that add nothing to their own
/// trusted main checkout. Trust left from an earlier worktree there goes
/// first.
fn trust_matching(trust: &TrustStore, project_dir: &Path, set: &Path, names: &[&str]) -> Result<(), String> {
    for name in names {
        let (worktree, main) = set_worktree(project_dir, set, name)?;
        trust.forget(&worktree)?;
        trust.trust_matching_worktree(&main, &worktree)?;
    }
    Ok(())
}

/// The trust of `set` and of its worktrees `names`, each with the folder it
/// was made from when that is not trusted either.
fn set_review(
    trust: &TrustStore,
    project_dir: &Path,
    set: &Path,
    names: &[&str],
    kind: Option<AgentKind>,
) -> Result<Vec<SetFolderTrust>, String> {
    let mut own = trust.review(set, kind)?;
    if !own.trusted {
        let project = trust.review(project_dir, kind)?;
        if !project.trusted {
            own.project_differs = differing_settings_files(set, project_dir);
            own.project = Some(Box::new(project));
        }
    }
    let mut reviews = vec![SetFolderTrust { repository: None, trust: own }];
    for name in names {
        let (worktree, main) = set_worktree(project_dir, set, name)?;
        let trust = worktree_review(trust, &main, &worktree, kind)?;
        reviews.push(SetFolderTrust { repository: Some(name.to_string()), trust });
    }
    Ok(reviews)
}

/// The trust of the set `folder` of `project` and of its worktrees
/// `repositories` now, for a review that must be read again.
#[tauri::command]
pub async fn agent_session_set_trust(
    project: String,
    folder: String,
    repositories: Vec<String>,
    agent: Option<String>,
) -> Result<Vec<SetFolderTrust>, String> {
    let kind = agent.as_deref().map(AgentKind::parse).transpose()?;
    blocking(move || {
        let project_dir = project_folder(&project)?;
        let set = crate::sync::session_set_of(&project_dir, Path::new(&folder))?;
        let names: Vec<&str> = repositories.iter().map(String::as_str).collect();
        set_review(&TrustStore::default_location()?, &project_dir, &set, &names, kind)
    })
    .await
}

/// Trust the folders `accepted` of the set `folder` of `project`, each as
/// the user was shown it. All of them are saved, or none when one changed.
#[tauri::command]
pub async fn agent_session_trust_set(project: String, folder: String, accepted: Vec<ShownSetFolder>) -> Result<(), String> {
    blocking(move || trust_set(&TrustStore::default_location()?, &project_folder(&project)?, Path::new(&folder), &accepted)).await
}

fn trust_set(trust: &TrustStore, project_dir: &Path, folder: &Path, accepted: &[ShownSetFolder]) -> Result<(), String> {
    let set = crate::sync::session_set_of(project_dir, folder)?;
    let mut folders = Vec::new();
    for review in accepted {
        let (own, made_from) = match &review.repository {
            Some(name) => set_worktree(project_dir, &set, name)?,
            None => (set.clone(), project_dir.to_path_buf()),
        };
        if let Some(shown) = &review.shown_project {
            folders.push((made_from, shown));
        }
        folders.push((own, &review.shown));
    }
    let folders: Vec<(&Path, &ShownFolder)> = folders.iter().map(|(folder, shown)| (folder.as_path(), *shown)).collect();
    trust.accept(&folders)
}

/// Refuse to launch `record`'s session while a repository of its set is not
/// trusted: its agent runs git there, and with it that repository's own
/// hooks. The set folder has the launch's own check. Blocks.
pub(super) fn check_set_trusted(record: &SessionRecord, trust: &TrustStore) -> Result<(), String> {
    if !record.runs_in_set() {
        return Ok(());
    }
    for repository in &record.repositories {
        if !trust.is_trusted_for(Path::new(&repository.folder), record.agent)? {
            return Err(format!(
                "Trust the folder '{}' before this session starts. Press Resume to review {}.",
                repository.folder, repository.name
            ));
        }
    }
    Ok(())
}

/// Add a worktree of each of `repositories` to the session `session_id`,
/// which must run in a set. The session may be running: its agent finds them
/// as folders beside the others. Returns them with their trust. All are
/// added, or none.
#[tauri::command]
pub async fn agent_session_add_repositories(
    app: AppHandle,
    session_id: String,
    repositories: Vec<String>,
) -> Result<SessionSet, String> {
    let record = load_saved_record(&session_id).await?;
    let (added, entries) = blocking(move || add_to_set(&record, &repositories, &TrustStore::default_location()?)).await?;
    let event = SessionEvent::RepositoriesAdded { repositories: entries.clone() };
    // A running session keeps its own copy of the record, so the event
    // changes it there.
    if let Some(event) = app.state::<Hub>().record_if_live(&session_id, event) {
        change_saved_record(&session_id, move |record| record.with_added(&entries)).await?;
        record_saved_event(&app, &session_id, event).await?;
    }
    super::agent_sessions::announce_sessions_changed(&app);
    Ok(added)
}

fn add_to_set(
    record: &SessionRecord,
    names: &[String],
    trust: &TrustStore,
) -> Result<(SessionSet, Vec<SessionRepository>), String> {
    let branch = set_branch(record).ok_or("Only a session that runs in its own folder of worktrees can take another repository.")?;
    if record.archived {
        return Err("Unarchive the session before you add a repository to it.".to_string());
    }
    let project_dir = project_folder(&record.project)?;
    let created = crate::sync::add_to_session_set(&read_parsed(&record.project)?, Path::new(&record.folder), branch, names)?;
    let set = PathBuf::from(&created.folder);
    let added: Vec<&str> = names.iter().map(String::as_str).collect();
    trust_matching(trust, &project_dir, &set, &added)?;
    let mut review = set_review(trust, &project_dir, &set, &added, Some(record.agent))?;
    // The set folder was reviewed when the session started.
    review.retain(|folder| folder.repository.is_some());
    let entries = created
        .repositories
        .iter()
        .map(|made| {
            let worktree = Some((branch.to_string(), made.start_branch.clone()));
            repository_now(made.name.clone(), Path::new(&made.folder), worktree, &record.project)
        })
        .collect();
    Ok((SessionSet { created, trust: review }, entries))
}

/// The branch every worktree of `record`'s set is on, if it runs in one.
fn set_branch(record: &SessionRecord) -> Option<&str> {
    record.repositories.iter().find_map(|repository| repository.branch.as_deref())
}

/// Make the set of `record`'s session again, or the parts of it that are
/// gone, so the session can resume where it ran. Returns the events that
/// tell the user. As for a session with one worktree: a branch that is gone
/// starts again, a worktree comes back on the branch it was removed on, and
/// one whose settings add nothing to its trusted main checkout is trusted.
/// Otherwise the error asks for a review, and the next resume finds the
/// folders there. Blocks.
pub(super) fn restore_set(record: &mut SessionRecord) -> Result<Vec<SessionEvent>, String> {
    let Some(branch) = set_branch(record).map(str::to_string) else { return Ok(Vec::new()) };
    let (project, project_dir) = (read_parsed(&record.project)?, project_folder(&record.project)?);
    let (store, trust) = (TranscriptStore::default_location()?, TrustStore::default_location()?);
    let set = PathBuf::from(&record.folder);
    if worktree_gone(&set) {
        trust.forget(&set)?;
    }
    let made = crate::sync::restore_session_set_folder(&project, &set, &branch)
        .map_err(|e| format!("Could not make this session's folder again: {}", e))?;
    let mut events = Vec::new();
    if let Some(warnings) = made {
        trust.trust_matching_worktree(&project_dir, &set)?;
        events.extend(warnings.into_iter().map(|message| SessionEvent::LaunchNotice { message }));
    }
    let mut to_review = Vec::new();
    for repository in record.repositories.clone() {
        let mut view = record.for_repository(&repository);
        let (event, trusted) = match restore_repository(&mut view, &repository, &project, &project_dir, &store, &trust)? {
            Some(restored) => restored,
            None => continue,
        };
        if !trusted {
            to_review.push(format!("{}: {}", repository.name, review_needed(&event)));
        }
        *record = record.clone().with_repository(&repository.name, |saved| {
            saved.start_branch = view.worktree_start_branch.clone();
            saved.other_branch = view.worktree_other_branch.clone();
        });
        events.push(event.in_repository(Some(&repository.name)));
    }
    match to_review.is_empty() {
        true => Ok(events),
        false => Err(to_review.join(" ")),
    }
}

/// Restore the worktree of `repository`, which `view` is the session's view
/// of. Returns the event for the user and whether the worktree is trusted, or
/// `None` when it was there and needs no word.
fn restore_repository(
    view: &mut SessionRecord,
    repository: &SessionRepository,
    project: &Project,
    project_dir: &Path,
    store: &TranscriptStore,
    trust: &TrustStore,
) -> Result<Option<(SessionEvent, bool)>, String> {
    let (name, folder) = (&repository.name, PathBuf::from(&repository.folder));
    let Some(branch) = &repository.branch else { return Ok(None) };
    if !worktree_gone(&folder) {
        if crate::sync::lost_git_record(&folder) {
            return Err(format!(
                "{} is no longer a git worktree, so this session cannot start. Removing it may have stopped part way. \
                 Move or delete that folder, then resume the session, and Automatic makes the worktree again.",
                folder.display()
            ));
        }
        // Already trusted or not, that has not changed. The launch checks it.
        return Ok(other_branch_notice(view, &folder)?.map(|event| (event, true)));
    }
    trust.forget(&folder)?;
    let remember = |other: Option<&str>| remember_set_branch(store, &view.id, name, other);
    let restored = crate::sync::restore_session_worktree(project, &folder, branch, repository.other_branch.as_deref(), &remember)
        .map_err(|e| format!("Could not make this session's removed worktree of {} again: {}", name, e))?;
    let main = crate::core::project_repository(&canonical(project_dir)?, Some(name))?;
    let trusted = if restored.pull_request {
        trust.pull_request_worktree_trust(&folder)?.trusted
    } else {
        trust.trust_matching_worktree(&main, &folder)?
    };
    let recreated = restored.branch_recreated;
    let event = take_restored_worktree(view, restored);
    if recreated {
        // Saved now, since the new start holds even if the session does not
        // start.
        let start = view.worktree_start_branch.clone();
        store.update_record(&view.id, |saved| Some(saved.with_repository(name, |r| r.start_branch = start)))?;
    }
    Ok(Some((event, trusted)))
}

/// Save `other` as the branch the worktree of repository `name` in session
/// `id` is removed on, or clear it.
fn remember_set_branch(store: &TranscriptStore, id: &str, name: &str, other: Option<&str>) -> Result<(), String> {
    change_record_if_saved(store, id, |record| {
        record.with_repository(name, |repository| repository.other_branch = other.map(str::to_string))
    })
}

/// After archiving session `session_id`, remove the worktree of each of its
/// repositories that holds no work, with the checks and the setting that a
/// single worktree has, and then the set folder. A repository that holds
/// work is kept, and so is the set folder around it. Empty for a session
/// that runs in no set. Blocks.
pub(super) fn archive_set_cleanup(sessions: &SessionRegistry, session_id: &str) -> Vec<ArchiveCleanup> {
    let store = TranscriptStore::default_location();
    let record = match store.as_ref().map_err(String::clone).and_then(|store| store.load_record(session_id)) {
        Ok(record) => record,
        Err(e) => {
            // Nothing was removed, so nothing is lost. The archive stands.
            eprintln!("[automatic] could not read archived session {} to remove its folder: {}", session_id, e);
            return Vec::new();
        }
    };
    if !record.runs_in_set() || record.orchestrator_run.is_some() || record.orchestrator_id.is_some() {
        return Vec::new();
    }
    let setting = crate::core::read_settings().map(|s| s.agent_sessions_archive_removes_worktree);
    if setting == Ok(false) {
        return Vec::new();
    }
    let in_use = || folder_in_use_now(&record, sessions);
    let blocked = match setting {
        Err(e) => Some(crate::sync::SessionWorktreeRemoval::failed(format!("Could not read your settings: {}", e))),
        Ok(_) if in_use() => Some(crate::sync::SessionWorktreeRemoval::new(
            crate::sync::WorktreeRemoval::KeptInUse,
            crate::sync::BranchRemoval::KeptWithWorktree,
        )),
        Ok(_) => None,
    };
    let mut cleanups: Vec<ArchiveCleanup> = record
        .repositories
        .iter()
        .filter_map(|repository| {
            let branch = repository.branch.clone()?;
            let removal = blocked.clone().unwrap_or_else(|| {
                let remember = |other: Option<&str>| {
                    let store = TranscriptStore::default_location()?;
                    remember_set_branch(&store, &record.id, &repository.name, other)
                };
                remove_checkout_of(&record.for_repository(repository), &branch, None, &in_use, &remember)
                    .unwrap_or_else(crate::sync::SessionWorktreeRemoval::failed)
            });
            Some(ArchiveCleanup { repository: Some(repository.name.clone()), folder: repository.folder.clone(), branch_name: branch, removal })
        })
        .collect();
    let all_gone = record.repositories.iter().all(|r| std::fs::symlink_metadata(&r.folder).is_err());
    if blocked.is_none() && all_gone {
        if let (Some(problem), Some(last)) = (remove_set_folder(&record), cleanups.last_mut()) {
            last.removal.add_problem(problem);
        }
    }
    cleanups
}

/// Remove the set folder of `record`, whose worktrees are gone, and forget
/// its trust. Returns why it was kept, for the user.
fn remove_set_folder(record: &SessionRecord) -> Option<String> {
    let set = Path::new(&record.folder);
    let removed = read_parsed(&record.project).and_then(|project| crate::sync::remove_session_set_folder(&project, set));
    match removed {
        Ok(SetFolderRemoval::Removed) => TrustStore::default_location()
            .and_then(|trust| trust.forget(set))
            .err()
            .map(|e| format!("Automatic could not forget that you trusted the session's folder: {}", e)),
        Ok(SetFolderRemoval::Kept { files, count }) => {
            let more = if count > files.len() { format!(" and {} more", count - files.len()) } else { String::new() };
            Some(format!(
                "The session's folder {} was kept, because it holds files outside the repositories: {}{}.",
                set.display(),
                files.join(", "),
                more
            ))
        }
        Err(e) => Some(format!("The session's folder {} was not removed: {}", set.display(), e)),
    }
}

#[cfg(test)]
#[path = "session_sets_tests.rs"]
mod tests;
